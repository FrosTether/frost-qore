package dev.finux.qoin;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.Arrays;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/** A single encrypted QNA wallet. Legacy QMEGEN01 copies remain readable. */
final class Vault {
    static final int SIZE=26890, OLD=12352;
    private static native int core(int mode,byte[] password,byte[] file,byte[] publicData);
    private static final boolean available;
    static {
        boolean ok=false;
        try {
            System.loadLibrary("qoin_wallet");
            System.loadLibrary("qoin_android");
            ok=true;
        } catch (LinkageError e) {ok=false;}
        available=ok;
    }
    static class Problem extends IOException {Problem(String message){super(message);}}
    final File vault,home;
    Vault(File dir){home=dir;vault=new File(dir,"genesis.qme");}
    static byte[] ascii(String s){return s.getBytes(StandardCharsets.US_ASCII);}
    static byte[] read(InputStream source)throws IOException {
        if(source==null)throw new Problem("File provider returned no data. Try a local copy.");
        try(DataInputStream in=new DataInputStream(new BufferedInputStream(source))){
            byte[] tag=new byte[8];in.readFully(tag);
            int size=Arrays.equals(tag,ascii("QMEGEN01"))?OLD:Arrays.equals(tag,ascii("QMEQNA02"))?SIZE:0;
            if(size==0)throw new Problem("Unknown wallet type. Choose a .qme backup.");
            byte[] data=new byte[size];System.arraycopy(tag,0,data,0,8);
            in.readFully(data,8,size-8);
            if(in.read()!=-1)throw new Problem("Extra data found. Choose the original .qme file.");
            return data;
        }catch(EOFException e){throw new Problem("Incomplete file. Check that your backup finished saving.");}
    }
    private static String hex(byte[] src,int off) {
        char[] result=new char[64];
        for(int i=0;i<32;i++){
            int n=src[off+i]&255;
            result[i*2]=Character.forDigit(n>>>4,16);result[i*2+1]=Character.forDigit(n&15,16);
        }
        return new String(result);
    }
    private static void call(int mode,byte[] pass,byte[] file,byte[] output)throws IOException{
        if(!available)throw new Problem("F01 · Frost-qore could not load. This build needs ARM64 Android 13 or newer.");
        int rc;
        try{rc=core(mode,pass,file,output);}catch(LinkageError e){throw new Problem("F02 · Incompatible native library.");}
        switch(rc){
            case 0:return;
            case 1:throw new Problem("F10 · Check the passphrase length and backup format.");
            case 2:throw new Problem("F11 · Device randomness unavailable.");
            case 3:throw new Problem("F12 · Password protection failed. Close other apps and retry.");
            case 4:throw new Problem("F13 · ML-DSA key generation failed.");
            case 5:throw new Problem("F14 · Encryption failed. No new wallet saved.");
            case 6:throw new Problem("F15 · Wrong passphrase or damaged backup.");
            case 7:throw new Problem("F16 · QNA key or signature check failed.");
            default:throw new Problem("F17 · Frost-qore stopped during verification.");
        }
    }
    static String[] process(byte[] data,byte[] password,boolean create)throws Exception {
        byte[] info=new byte[192];
        if(data.length==OLD && !create){
            byte[] prefix=java.nio.ByteBuffer.allocate(56).put(ascii("QMEGEN01")).putInt(1337)
                .put(new byte[]{1,1,19,1}).putInt(65536).putInt(3).put(new byte[32]).array();
            if(!Arrays.equals(prefix,Arrays.copyOf(data,56)))throw new Problem("Legacy header mismatch.");
            String[] locks=new String[3];
            for(int i=0;i<3;i++){
                Mac mac=Mac.getInstance("HmacSHA256");
                mac.init(new SecretKeySpec(password,"HmacSHA256"));
                mac.update(ascii("Qoin.me/mainnet/genesis/v1"));mac.update((byte)0);mac.update(data,0,88);mac.update((byte)i);
                byte[] digest=mac.doFinal(),pass=new byte[64],inner=new byte[4096];
                try{
                    for(int j=0;j<32;j++){
                        pass[2*j]=(byte)Character.forDigit((digest[j]&255)>>>4,16);
                        pass[2*j+1]=(byte)Character.forDigit(digest[j]&15,16);
                    }
                    System.arraycopy(ascii("QDEVSK01"),0,inner,0,8);
                    System.arraycopy(data,88+i*4088,inner,8,4088);
                    call(2,pass,inner,info);locks[i]=hex(info,0);
                    for(int j=0;j<i;j++)if(locks[i].equals(locks[j]))throw new Problem("Duplicate legacy key.");
                }finally{Arrays.fill(pass,(byte)0);Arrays.fill(digest,(byte)0);}
            }
            return locks;
        }
        call(create?1:0,password,data,info);
        String[] result=new String[6];
        for(int i=0;i<6;i++)result[i]=hex(info,i*32);
        return result;
    }
    byte[] load()throws IOException{return read(new FileInputStream(vault));}
    private void requireEmpty()throws IOException{
        if(vault.exists())throw new Problem("Wallet already present. Unlock it to continue.");
    }
    private void install(byte[] data)throws IOException {
        synchronized(Vault.class){
            requireEmpty();
            File tmp=null;
            try {
                tmp=File.createTempFile("wallet-",".tmp",home);
                try(FileOutputStream out=new FileOutputStream(tmp)){
                    out.write(data);out.getFD().sync();
                }
                if(!MessageDigest.isEqual(data,read(new FileInputStream(tmp))))throw new IOException();
                requireEmpty();
                if(!tmp.renameTo(vault))throw new Problem("F22 · Could not save in private storage.");
                if(!MessageDigest.isEqual(data,load()))throw new Problem("F23 · Wallet exists. Reopen it before continuing.");
            }catch(Problem e){throw e;}
            catch(IOException e){throw new Problem("F21 · Could not write or verify private storage. Check free space.");}
            finally{if(tmp!=null&&tmp.exists())tmp.delete();}
        }
    }
    String[] create(byte[] pass)throws Exception {
        requireEmpty();
        byte[] data=new byte[SIZE];
        String[] ids=process(data,pass,true);
        if(!Arrays.equals(ids,process(data,pass,false)))throw new Problem("F18 · Wallet self-check failed.");
        install(data);
        return ids;
    }
    String[] open(byte[] pass)throws Exception{return process(load(),pass,false);}
    String[] importOrVerify(InputStream stream,byte[] pass,boolean verify)throws Exception{
        byte[] data=read(stream);
        if(verify&&!MessageDigest.isEqual(data,load()))throw new Problem("Selected file differs from this wallet.");
        if(!verify)requireEmpty();
        String[] ids=process(data,pass,false);
        if(!verify)install(data);
        return ids;
    }
}
