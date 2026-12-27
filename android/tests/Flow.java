package dev.finux.qoin;
import java.io.*;
import java.nio.file.*;
import java.util.Arrays;
import java.security.*;
import javax.crypto.*;
import javax.crypto.spec.*;

public final class Flow {
    interface Try {void go() throws Exception;}
    static void deny(Try t)throws Exception{
        try {t.go();} catch(IOException|GeneralSecurityException expected){return;}
        throw new AssertionError("Unexpected success");
    }
    static void ok(boolean b){if(!b)throw new AssertionError("wallet mismatch");}
    public static void main(String[] args)throws Exception{
        test(new File(args[0]));
        keyless(new File(args[0]));
        System.out.println("PASS JNI wallet, QNA, clean restore, Recovery Key, phone key, verify, tamper and overwrite checks");
    }
    /** A wallet with no passphrase: the phone copy opens it, the Recovery Key restores it elsewhere. */
    static void keyless(File tmp)throws Exception{
        File one=Files.createTempDirectory(tmp.toPath(),"old").toFile();
        File two=Files.createTempDirectory(tmp.toPath(),"new").toFile();
        Vault old=new Vault(one),fresh=new Vault(two);
        byte[] secret=KeyFile.create();
        ok(KeyFile.valid(secret)&&!Arrays.equals(secret,KeyFile.create()));
        String[] ids=old.create(secret);

        // Stand-in for the Android Keystore key.
        SecretKey k=new SecretKeySpec(new SecureRandom().generateSeed(32),"AES");
        Cipher c=Cipher.getInstance("AES/GCM/NoPadding");c.init(Cipher.ENCRYPT_MODE,k);
        byte[] blob=KeyFile.seal(c,KeyFile.BIOMETRIC,secret);
        ok(blob[8]==KeyFile.BIOMETRIC&&blob[9]==1);
        ok(Arrays.equals(ids,old.open(unseal(k,blob))));
        for(int i=0;i<blob.length;i++){
            byte[] bad=blob.clone();bad[i]^=1;
            deny(()->unseal(k,bad));
        }
        for(int n:new int[]{0,10,37,blob.length-1})deny(()->unseal(k,Arrays.copyOf(blob,n)));
        c.init(Cipher.ENCRYPT_MODE,k);
        ok(KeyFile.seal(c,KeyFile.SCREEN_LOCK,Vault.ascii("a chosen passphrase"))[9]==0);

        // The phone is lost. Only the two saved files remain.
        String line=new String(secret,"US-ASCII");
        byte[] saved=old.load();
        for(String form:new String[]{line,line+"\n","  "+line+"\r\n"})ok(Arrays.equals(secret,key(form)));
        ok(Arrays.equals(ids,fresh.importOrVerify(new ByteArrayInputStream(saved),key(line+"\n"),false)));
        ok(Arrays.equals(ids,fresh.open(key(line))));
        for(int i=0;i<line.length();i++){
            char[] typo=line.toCharArray();typo[i]=typo[i]=='1'?'2':'1';
            deny(()->key(new String(typo)));
        }
        for(String bad:new String[]{"",line.substring(1),line.substring(0,76),line+line,line.toUpperCase()})deny(()->key(bad));
        deny(()->old.open(KeyFile.create()));

        // The optional account backup restores with that one file.
        byte[] all=KeyFile.bundle(secret,saved);
        ok(all.length==KeyFile.BUNDLE&&KeyFile.isBundle(new ByteArrayInputStream(all)));
        ok(!KeyFile.isBundle(new ByteArrayInputStream(saved))&&!KeyFile.isBundle(new ByteArrayInputStream(new byte[3])));
        fresh.vault.delete();
        byte[][] both=KeyFile.unbundle(new ByteArrayInputStream(all));
        ok(Arrays.equals(ids,fresh.importOrVerify(new ByteArrayInputStream(both[1]),both[0],false)));
        deny(()->Vault.read(new ByteArrayInputStream(all)));
        deny(()->KeyFile.bundle(Vault.ascii("a chosen passphrase"),saved));
        for(int n:new int[]{0,8,85,all.length-1,all.length+1})deny(()->KeyFile.unbundle(new ByteArrayInputStream(Arrays.copyOf(all,n))));
        for(int i:new int[]{0,8,20,80,84}){
            byte[] bad=all.clone();bad[i]^=1;
            deny(()->KeyFile.unbundle(new ByteArrayInputStream(bad)));
        }
        fresh.vault.delete();
        byte[] bad=all.clone();bad[all.length-1]^=1;
        byte[][] torn=KeyFile.unbundle(new ByteArrayInputStream(bad));
        deny(()->fresh.importOrVerify(new ByteArrayInputStream(torn[1]),torn[0],false));
        ok(!fresh.vault.exists());
        old.vault.delete();fresh.vault.delete();one.delete();two.delete();
    }
    static byte[] key(String text)throws Exception{return KeyFile.read(new ByteArrayInputStream(text.getBytes("US-ASCII")));}
    static byte[] unseal(SecretKey k,byte[] blob)throws Exception{
        KeyFile.parse(blob);
        Cipher c=Cipher.getInstance("AES/GCM/NoPadding");
        c.init(Cipher.DECRYPT_MODE,k,new GCMParameterSpec(128,KeyFile.iv(blob)));
        return KeyFile.open(c,blob);
    }
    static void test(File tmp)throws Exception{
        File one=Files.createTempDirectory(tmp.toPath(),"first").toFile();
        File two=Files.createTempDirectory(tmp.toPath(),"second").toFile();
        Vault a=new Vault(one),b=new Vault(two);
        byte[] pass=new byte[40];new SecureRandom().nextBytes(pass);
        try{
            String[] ids=a.create(pass);
            byte[] data=a.load();
            ok(data.length==33846&&ids.length==6);
            for(int i=0;i<ids.length;i++){
                ok(ids[i].matches("[0-9a-f]{64}"));
                for(int j=0;j<i;j++)ok(!ids[j].equals(ids[i]));
            }
            ok(Arrays.equals(ids,new Vault(one).open(pass)));
            deny(()->a.create(pass));
            pass[0]^=1;
            deny(()->b.importOrVerify(new ByteArrayInputStream(data),pass,false));
            pass[0]^=1;
            for(int pos:new int[]{0,11,21,24,63,20400,26889}){
                byte[] bad=data.clone();bad[pos]^=1;
                deny(()->b.importOrVerify(new ByteArrayInputStream(bad),pass,false));
            }
            for(int size:new int[]{0,8,4096,33845,33847}){
                deny(()->b.importOrVerify(new ByteArrayInputStream(Arrays.copyOf(data,size)),pass,false));
            }
            ok(!b.vault.exists());
            ok(Arrays.equals(ids,b.importOrVerify(new ByteArrayInputStream(data),pass,false)));
            ok(Arrays.equals(ids,b.importOrVerify(new ByteArrayInputStream(data),pass,true)));
            deny(()->b.importOrVerify(new ByteArrayInputStream(data),pass,false));
            ok(Arrays.equals(data,b.load()));
        }finally{
            Arrays.fill(pass,(byte)0);
            a.vault.delete();b.vault.delete();one.delete();two.delete();
        }
    }
}
