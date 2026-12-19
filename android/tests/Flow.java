package dev.finux.qoin;
import java.io.*;
import java.nio.file.*;
import java.util.Arrays;
import java.security.SecureRandom;

public final class Flow {
    interface Try {void go() throws Exception;}
    static void deny(Try t)throws Exception{
        try {t.go();} catch(IOException expected){return;}
        throw new AssertionError("Unexpected success");
    }
    static void ok(boolean b){if(!b)throw new AssertionError("wallet mismatch");}
    public static void main(String[] args)throws Exception{
        test(new File(args[0]));
        System.out.println("PASS JNI wallet, QNA, clean restore, verify, tamper and overwrite checks");
    }
    static void test(File tmp)throws Exception{
        File one=Files.createTempDirectory(tmp.toPath(),"first").toFile();
        File two=Files.createTempDirectory(tmp.toPath(),"second").toFile();
        Vault a=new Vault(one),b=new Vault(two);
        byte[] pass=new byte[40];new SecureRandom().nextBytes(pass);
        try{
            String[] ids=a.create(pass);
            byte[] data=a.load();
            ok(data.length==26890&&ids.length==6);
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
            for(int size:new int[]{0,8,4096,26889,26891}){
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
