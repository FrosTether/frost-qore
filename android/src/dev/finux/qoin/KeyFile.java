package dev.finux.qoin;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.security.*;
import java.util.Arrays;
import javax.crypto.Cipher;

/**
 * Secrets for wallets made without a passphrase.
 * A Recovery Key is one line, QMEKEY1:(64 hex):(4 hex check). The whole line is the
 * password of an ordinary QMEQNA03 wallet, so the .qme format does not change.
 * A phone copy is that password (or a chosen passphrase) sealed by a key the phone holds.
 */
final class KeyFile {
    static final int LINE=77, HEAD=10, IV=12, TAG=16;
    /** What unlocks the phone copy. Fixed when it is sealed. */
    static final byte BIOMETRIC=1, SCREEN_LOCK=2;
    private static final byte[] MAGIC=Vault.ascii("QMEDKY01");
    private KeyFile(){}

    private static void hex(byte[] src,int n,byte[] out,int at){
        for(int i=0;i<n;i++){
            out[at+2*i]=(byte)Character.forDigit((src[i]&255)>>>4,16);
            out[at+2*i+1]=(byte)Character.forDigit(src[i]&15,16);
        }
    }
    private static void check(byte[] line,byte[] out,int at)throws GeneralSecurityException{
        MessageDigest d=MessageDigest.getInstance("SHA-256");
        d.update(line,0,72);
        hex(d.digest(),2,out,at);
    }
    static byte[] create()throws GeneralSecurityException{
        byte[] raw=new byte[32],line=new byte[LINE];
        new SecureRandom().nextBytes(raw);
        System.arraycopy(Vault.ascii("QMEKEY1:"),0,line,0,8);
        hex(raw,32,line,8);
        Arrays.fill(raw,(byte)0);
        line[72]=':';
        check(line,line,73);
        return line;
    }
    static boolean valid(byte[] line)throws GeneralSecurityException{
        if(line.length!=LINE||line[72]!=':')return false;
        byte[] head=Vault.ascii("QMEKEY1:");
        for(int i=0;i<8;i++)if(line[i]!=head[i])return false;
        for(int i=8;i<72;i++)if(!(line[i]>='0'&&line[i]<='9'||line[i]>='a'&&line[i]<='f'))return false;
        byte[] want=new byte[4];
        check(line,want,0);
        return MessageDigest.isEqual(want,Arrays.copyOfRange(line,73,LINE));
    }
    /** Reads a saved Recovery Key. Spaces and line ends around the line are ignored. */
    static byte[] read(InputStream source)throws IOException,GeneralSecurityException{
        if(source==null)throw new Vault.Problem("File provider returned no data. Try a local copy.");
        byte[] buf=new byte[256];
        try(InputStream in=source){
            int n=0,r;
            while(n<buf.length&&(r=in.read(buf,n,buf.length-n))!=-1)n+=r;
            int a=0,b=n;
            while(a<b&&buf[a]<=' '&&buf[a]>=0)a++;
            while(b>a&&buf[b-1]<=' '&&buf[b-1]>=0)b--;
            byte[] line=Arrays.copyOfRange(buf,a,b);
            if(n==buf.length||!valid(line)){
                Arrays.fill(line,(byte)0);
                throw new Vault.Problem("That isn't a complete Recovery Key. Choose the .qkey file you saved.");
            }
            return line;
        }finally{Arrays.fill(buf,(byte)0);}
    }

    /**
     * An optional account backup: the Recovery Key and the .qme wallet in one file, so
     * whoever can read the file can open the wallet. Only made when the owner asks for it.
     */
    static final int BUNDLE=8+LINE+Vault.SIZE;
    private static final byte[] ACCOUNT=Vault.ascii("QMEACC01");
    static byte[] bundle(byte[] line,byte[] wallet)throws IOException,GeneralSecurityException{
        if(!valid(line)||wallet.length!=Vault.SIZE)throw new Vault.Problem("This wallet can't make an account backup.");
        byte[] out=Arrays.copyOf(ACCOUNT,BUNDLE);
        System.arraycopy(line,0,out,8,LINE);
        System.arraycopy(wallet,0,out,8+LINE,wallet.length);
        return out;
    }
    static boolean isBundle(InputStream source)throws IOException{
        if(source==null)throw new Vault.Problem("File provider returned no data. Try a local copy.");
        try(DataInputStream in=new DataInputStream(source)){
            byte[] head=new byte[8];in.readFully(head);
            return Arrays.equals(head,ACCOUNT);
        }catch(EOFException e){return false;}
    }
    /** Returns the Recovery Key, then the wallet file. */
    static byte[][] unbundle(InputStream source)throws IOException,GeneralSecurityException{
        if(source==null)throw new Vault.Problem("File provider returned no data. Try a local copy.");
        byte[] all=new byte[BUNDLE];
        try(DataInputStream in=new DataInputStream(new BufferedInputStream(source))){
            in.readFully(all);
            byte[] line=Arrays.copyOfRange(all,8,8+LINE);
            if(in.read()!=-1||!Arrays.equals(ACCOUNT,Arrays.copyOf(all,8))||!valid(line)){
                Arrays.fill(line,(byte)0);
                throw new Vault.Problem("This account backup is damaged. Use your Recovery Key and .qme backup.");
            }
            return new byte[][]{line,Arrays.copyOfRange(all,8+LINE,BUNDLE)};
        }catch(EOFException e){throw new Vault.Problem("Incomplete account backup. Check that it finished uploading.");}
        finally{Arrays.fill(all,(byte)0);}
    }

    /** Header: magic, how it unlocks, and whether the secret is a Recovery Key. */
    private static byte[] header(byte auth,boolean recovery){
        byte[] h=Arrays.copyOf(MAGIC,HEAD);
        h[8]=auth;h[9]=(byte)(recovery?1:0);
        return h;
    }
    static byte[] seal(Cipher c,byte auth,byte[] secret)throws GeneralSecurityException{
        byte[] h=header(auth,valid(secret)),iv=c.getIV();
        if(iv==null||iv.length!=IV)throw new GeneralSecurityException("nonce");
        c.updateAAD(h);
        byte[] sealed=c.doFinal(secret);
        byte[] out=Arrays.copyOf(h,HEAD+IV+sealed.length);
        System.arraycopy(iv,0,out,HEAD,IV);
        System.arraycopy(sealed,0,out,HEAD+IV,sealed.length);
        return out;
    }
    static void parse(byte[] blob)throws IOException{
        if(blob.length<HEAD+IV+TAG+16||blob.length>HEAD+IV+TAG+1024
            ||!Arrays.equals(MAGIC,Arrays.copyOf(blob,8))
            ||(blob[8]!=BIOMETRIC&&blob[8]!=SCREEN_LOCK)||(blob[9]&~1)!=0)
            throw new Vault.Problem("F40 · This phone's key file is damaged. Use your Recovery Key or passphrase.");
    }
    static byte[] iv(byte[] blob){return Arrays.copyOfRange(blob,HEAD,HEAD+IV);}
    static byte[] open(Cipher c,byte[] blob)throws IOException,GeneralSecurityException{
        parse(blob);
        c.updateAAD(blob,0,HEAD);
        return c.doFinal(blob,HEAD+IV,blob.length-HEAD-IV);
    }
}
