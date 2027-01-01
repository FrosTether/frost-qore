use qoin_consensus::{parse_hash, Payment};
use qoin_p2p::rpc;
use qoin_primitives::monetary::display;
use qoin_wallet::{address, new, password, restore, save, unlock};
use std::{env, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args().collect();
    let v: Vec<_> = a.iter().skip(1).map(String::as_str).collect();
    use qoin_wallet::frostmint as fm;
    use std::io::Read;
    let read_rc=|path:&str| -> std::io::Result<Vec<u8>> {
        let mut b=Vec::new();
        std::fs::File::open(path)?.take((fm::SIZE+1) as u64).read_to_end(&mut b)?;
        Ok(b)
    };
    match v.as_slice(){
 ["rc-new",out]=>{
 let (id,encrypted)=fm::export_new(password()?.as_bytes())?;
 save(Path::new(out),&encrypted)?;
 println!("{}",hex::encode(id));
 }
 ["rc-preview",src] | ["rc-import",src,_,_]=>{
 let b=read_rc(src)?;
 if b.starts_with(b"FMPROT01"){return Err("FMPROT01 prototype cannot be imported on mainnet".into())}
 let id=hex::encode(fm::inspect(&b,password()?.as_bytes())?);
 if v.len()==4 {
 if id!=v[2]{return Err("receive ID changed".into())}
 save(Path::new(v[3]),&b)?;
 }
 println!("{id}");
 }
 ["rc-sign",src,anchor,input,to,amount,fee,out]=>{
 let sk=fm::open(&read_rc(src)?,password()?.as_bytes())?;
 let tx=Payment::spend_mainnet(parse_hash(anchor)?,&sk,parse_hash(input)?,parse_hash(to)?,amount.parse()?,fee.parse()?)?;
 save(Path::new(out),&tx.bytes())?;
 }

 ["resolve",port,name]=>{
 qoin_consensus::name_code(name)?;
 println!("{}",rpc(*port,&format!("resolve {name}"))?);
 }
 ["register",port,path,name,out]=>{
 qoin_consensus::name_code(name)?;
 let status=rpc(*port,"status")?;
 let f:Vec<_>=status.split_whitespace().collect();
 if f.len()!=7 || !matches!(f[0],"QTST"|"QDEV"){return Err("unsupported node status".into())}
 let net=parse_hash(f[1])?;
 if (f[0]=="QTST") != (net==qoin_consensus::qtst()){return Err("network mismatch".into())}
 let sk=unlock(Path::new(path),password()?.as_bytes())?;
 let t=Payment::register_network(&net,parse_hash(f[3])?,&sk,name)?;
 save(Path::new(out),&t.bytes())?;
 eprintln!("Mine this signed registration within three blocks");
 println!("{}",hex::encode(address(&sk)?));
 }
 ["record-lesson",port,path,pack,out]=>{
 let pack=parse_hash(pack)?;
 let status=rpc(*port,"status")?;
 let f:Vec<_>=status.split_whitespace().collect();
 if f.len()!=7 || !matches!(f[0],"QTST"|"QDEV"){return Err("lesson records are on for QTST and QDEV only".into())}
 let net=parse_hash(f[1])?;
 if (f[0]=="QTST") != (net==qoin_consensus::qtst()){return Err("network mismatch".into())}
 let sk=unlock(Path::new(path),password()?.as_bytes())?;
 let t=Payment::lesson(&net,parse_hash(f[3])?,&sk,pack)?;
 save(Path::new(out),&t.bytes())?;
 eprintln!("Mine this signed lesson record within three blocks. Your wallet needs a name first.");
 println!("{}",hex::encode(pack));
 }
 ["approve-payout",port,path,part,to,amount,out]=>{
 let part=qoin_consensus::payout::Part::parse(part)?;
 let status=rpc(*port,"status")?;
 let f:Vec<_>=status.split_whitespace().collect();
 if f.len()!=7 || f[0]!="GENESIS-TEST" {return Err("payouts run on a GENESIS-TEST charter chain only".into())}
 let list=rpc(*port,"payouts")?;
 let row=list.lines().find(|l|l.starts_with(&format!("{} held=",part.name()))).ok_or("node reply")?;
 let serial=row.rsplit_once("next=").ok_or("node reply")?.1.parse()?;
 let (net,to)=(parse_hash(f[1])?,parse_hash(to)?);
 let sk=unlock(Path::new(path),password()?.as_bytes())?;
 let t=Payment::approve(&net,parse_hash(f[3])?,&sk,part,serial,to,amount.parse()?)?;
 save(Path::new(out),&t.bytes())?;
 eprintln!("Approves {} payout {serial}: {} to {}. Mine it within three blocks.",part.name(),display(t.amount),hex::encode(to));
 println!("{}",hex::encode(address(&sk)?));
 }
 ["approve-sheet",port,path,sheet,out]=>{
 // One approval for the next unpaid line of a Frozen AI reward sheet.
 let sheet=qoin_consensus::sheet::Sheet::parse(&std::fs::read_to_string(sheet)?)?;
 let part=sheet.part;
 let status=rpc(*port,"status")?;
 let f:Vec<_>=status.split_whitespace().collect();
 if f.len()!=7 || f[0]!="GENESIS-TEST" {return Err("payouts run on a GENESIS-TEST charter chain only".into())}
 let list=rpc(*port,"payouts")?;
 let row=list.lines().find(|l|l.starts_with(&format!("{} held=",part.name()))).ok_or("node reply")?;
 let serial:u64=row.rsplit_once("next=").ok_or("node reply")?.1.parse()?;
 let field=|l:&str,k:&str|l.split_whitespace().find_map(|w|w.strip_prefix(k)).map(str::to_string);
 let mut made=Vec::new();
 for l in list.lines().filter(|l|l.starts_with(&format!("paid {} ",part.name()))){
  let (to,serial,atoms)=(field(l,"to=").ok_or("node reply")?,field(l,"serial=").ok_or("node needs the serial= update")?,field(l,"atoms=").ok_or("node reply")?);
  made.push((serial.parse()?,parse_hash(&to)?,atoms.parse()?));
 }
 let Some((line,to,amount))=sheet.next(serial,&made)? else {
  println!("Every line of this sheet is paid.");
  return Ok(());
 };
 let net=parse_hash(f[1])?;
 let sk=unlock(Path::new(path),password()?.as_bytes())?;
 let t=Payment::approve(&net,parse_hash(f[3])?,&sk,part,serial,to,amount)?;
 save(Path::new(out),&t.bytes())?;
 eprintln!("Sheet {} line {} of {}: approves {} to {}. Mine it within three blocks. One more payout key must approve the same line.",hex::encode(&sheet.digest()[..8]),line+1,sheet.lines.len(),display(amount),hex::encode(to));
 println!("{}",hex::encode(address(&sk)?));
 }
 ["lesson",port,pack]=>{
 println!("{}",rpc(*port,&format!("lesson {}",hex::encode(parse_hash(pack)?)))?);
 }
 ["backup-name",port,path,name,out]=>{
 let code=qoin_consensus::name_code(name)?;
 let owner=parse_hash(&rpc(*port,&format!("resolve {name}"))?)?;
 qoin_wallet::backup_named(Path::new(path),Path::new(out),password()?.as_bytes(),owner,code)?;
 println!("Verified {name} {}",hex::encode(owner));
 }
 ["restore-name",src,dst]=>{
 let (owner,name)=qoin_wallet::recover_named(Path::new(src),Path::new(dst),password()?.as_bytes())?;
 println!("{name} {}",hex::encode(owner));
 }
 ["new",path]=>println!("{}",hex::encode(new(Path::new(path),password()?.as_bytes())?)),
 // Offline recovery key (SLH-DSA-SHAKE-192s). Prints the lock a guard names.
 ["new-recovery",path]=>println!("{}",hex::encode(qoin_wallet::new_recovery(Path::new(path),password()?.as_bytes())?)),
 ["recovery-address",path]=>println!("{}",hex::encode(qoin_wallet::recovery_address(&qoin_wallet::unlock_recovery(Path::new(path),password()?.as_bytes())?)?)),
 ["backup-recovery",src,dst]=>println!("{}",hex::encode(qoin_wallet::backup_recovery(Path::new(src),Path::new(dst),password()?.as_bytes())?)),
 // Name RECOVERY_LOCK as WALLET's recovery key. Once per key; mine it within three blocks.
 ["guard",port,path,recovery,out]=>{
 let status=rpc(*port,"status")?;
 let f:Vec<_>=status.split_whitespace().collect();
 if f.len()!=7 {return Err("node reply".into())}
 let sk=unlock(Path::new(path),password()?.as_bytes())?;
 let t=Payment::guard(&parse_hash(f[1])?,parse_hash(f[3])?,&sk,parse_hash(recovery)?)?;
 save(Path::new(out),&t.bytes())?;
 eprintln!("{} names recovery key {}. Mine it within three blocks.",hex::encode(address(&sk)?),recovery);
 }
 // Signed with the recovery key: OLD is replaced by NEW. Mine it within three blocks.
 ["recover",port,recovery_key,old,new_lock,out]=>{
 let status=rpc(*port,"status")?;
 let f:Vec<_>=status.split_whitespace().collect();
 if f.len()!=7 {return Err("node reply".into())}
 let rk=qoin_wallet::unlock_recovery(Path::new(recovery_key),password()?.as_bytes())?;
 let r=qoin_consensus::recovery::Recovery::sign(&parse_hash(f[1])?,parse_hash(f[3])?,&rk,parse_hash(old)?,parse_hash(new_lock)?)?;
 save(Path::new(out),&r.bytes())?;
 eprintln!("Replaces {old} with {new_lock}. Mine it within three blocks.");
 }
 ["address",path]=>println!("{}",hex::encode(address(&unlock(Path::new(path),password()?.as_bytes())?)?)),
 ["restore"|"backup",src,dst]=>println!("{}",hex::encode(restore(Path::new(src),Path::new(dst),password()?.as_bytes())?)),
 [cmd @ ("balance"|"coins"),port,owner]=>println!("{}",rpc(*port,&format!("{cmd} {owner}"))?),
 ["sign-qtst",path,tip,input,to,amount,fee,out]=>{
 let sk=unlock(Path::new(path),password()?.as_bytes())?;
 let t=Payment::window(parse_hash(tip)?,&sk,parse_hash(input)?,parse_hash(to)?,amount.parse()?,fee.parse()?)?;
 save(Path::new(out),&t.bytes())?;
 eprintln!("QTST only. Spend valid for three blocks following {tip}");
 println!("{}",hex::encode(t.id(&qoin_consensus::qtst())));
 }
 ["sine",port,path,input,to,amount,fee,out]=>{
 let status=rpc(*port,"status")?;
 let f:Vec<_>=status.split_whitespace().collect();
 if f.len()!=7 || !matches!(f[0],"QTST"|"OM-REHEARSAL"){return Err("SINEing runs on QTST or OM-REHEARSAL only".into())}
 let net=parse_hash(f[1])?;
 if !qoin_consensus::sine_network(net){return Err("network mismatch".into())}
 let sk=unlock(Path::new(path),password()?.as_bytes())?;
 let t=Payment::sine(&net,parse_hash(f[3])?,&sk,parse_hash(input)?,parse_hash(to)?,amount.parse()?,fee.parse()?)?;
 save(Path::new(out),&t.bytes())?;
 eprintln!("SINEd {} plus fee {}. Mine it within {} blocks (about 24 hours) after {}",display(t.amount),display(t.fee),qoin_consensus::SINE_WINDOW,f[3]);
 println!("{}",hex::encode(t.id(&net)));
 }
 ["sign",path,net,input,to,amount,fee,out]=>{
 let sk=unlock(Path::new(path),password()?.as_bytes())?;
 let net=parse_hash(net)?;
 let t=Payment::issue(&net,&sk,parse_hash(input)?,parse_hash(to)?,amount.parse()?,fee.parse()?)?;
 save(Path::new(out),&t.bytes())?;
 eprintln!("QDEV offline signature for {} plus fee {}",display(t.amount),display(t.fee));
 println!("{}",hex::encode(t.id(&net)));
 }
 _=>return Err("qoinlocker register PORT WALLET NAME TX | record-lesson PORT WALLET PACK_ID TX | lesson PORT PACK_ID | approve-payout PORT WALLET training|audit LOCK ATOMS OUT | approve-sheet PORT WALLET SHEET OUT | resolve PORT NAME | backup-name PORT WALLET NAME BUNDLE | restore-name BUNDLE NEW_WALLET | new FILE | address FILE | backup/restore FROM TO | balance/coins PORT LOCK | sign-qtst FILE TIP INPUT LOCK ATOMS FEE OUT | sine PORT FILE INPUT LOCK ATOMS FEE OUT | sign FILE NETWORK INPUT LOCK ATOMS FEE OUT".into())
 }
    Ok(())
}
