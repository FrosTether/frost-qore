package dev.finux.qoin;
import android.content.Context;
import android.content.pm.PackageManager;
import android.hardware.biometrics.BiometricManager;
import android.hardware.biometrics.BiometricManager.Authenticators;
import android.security.keystore.*;
import java.io.*;
import java.nio.file.Files;
import java.security.*;
import javax.crypto.*;
import javax.crypto.spec.GCMParameterSpec;

/**
 * An AES-256 key made inside this phone's Android Keystore. It can't be exported, and each
 * use needs a fresh fingerprint or screen lock. It seals the wallet password on this phone.
 */
final class PhoneKey {
    private static final String STORE="AndroidKeyStore", ALIAS="qoin.phone.v1", MODE="AES/GCM/NoPadding";
    private final Context context;
    private final File file;
    PhoneKey(Context c,File dir){context=c;file=new File(dir,"phone.key");}

    boolean exists(){return file.exists();}
    byte[] load()throws IOException{
        byte[] blob=Files.readAllBytes(file.toPath());
        KeyFile.parse(blob);
        return blob;
    }
    boolean holdsRecoveryKey(){
        try{return exists()&&load()[9]==1;}catch(IOException e){return false;}
    }
    void forget(){
        file.delete();
        try{KeyStore ks=KeyStore.getInstance(STORE);ks.load(null);ks.deleteEntry(ALIAS);}
        catch(GeneralSecurityException|IOException ignored){}
    }
    /** Fingerprint if this phone has a strong one, otherwise the screen lock. */
    byte method()throws IOException{
        BiometricManager m=context.getSystemService(BiometricManager.class);
        if(m.canAuthenticate(Authenticators.BIOMETRIC_STRONG)==BiometricManager.BIOMETRIC_SUCCESS)return KeyFile.BIOMETRIC;
        if(m.canAuthenticate(Authenticators.DEVICE_CREDENTIAL)==BiometricManager.BIOMETRIC_SUCCESS)return KeyFile.SCREEN_LOCK;
        throw new Vault.Problem("Set a fingerprint, PIN or pattern in Android settings first, then try again.");
    }
    private void generate(byte method,boolean strongBox)throws GeneralSecurityException{
        KeyGenerator g=KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES,STORE);
        KeyGenParameterSpec.Builder b=new KeyGenParameterSpec.Builder(ALIAS,KeyProperties.PURPOSE_ENCRYPT|KeyProperties.PURPOSE_DECRYPT)
            .setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setUserAuthenticationRequired(true)
            .setUserAuthenticationParameters(0,method==KeyFile.BIOMETRIC?KeyProperties.AUTH_BIOMETRIC_STRONG:KeyProperties.AUTH_DEVICE_CREDENTIAL)
            .setUnlockedDeviceRequired(true).setIsStrongBoxBacked(strongBox);
        // A newly added fingerprint must not open the wallet.
        if(method==KeyFile.BIOMETRIC)b.setInvalidatedByBiometricEnrollment(true);
        g.init(b.build());
        g.generateKey();
    }
    /** Replaces any earlier phone key. The caller must already hold the wallet password. */
    Cipher sealer(byte method)throws GeneralSecurityException,IOException{
        forget();
        boolean strong=context.getPackageManager().hasSystemFeature(PackageManager.FEATURE_STRONGBOX_KEYSTORE);
        try{generate(method,strong);}
        catch(StrongBoxUnavailableException e){generate(method,false);}
        Cipher c=Cipher.getInstance(MODE);
        c.init(Cipher.ENCRYPT_MODE,key());
        return c;
    }
    Cipher opener(byte[] blob)throws GeneralSecurityException,IOException{
        Key k=key();
        try{
            if(k==null)throw new KeyPermanentlyInvalidatedException();
            Cipher c=Cipher.getInstance(MODE);
            c.init(Cipher.DECRYPT_MODE,k,new GCMParameterSpec(128,KeyFile.iv(blob)));
            return c;
        }catch(KeyPermanentlyInvalidatedException e){
            boolean recovery=blob[9]==1;
            forget();
            throw new Vault.Problem("Your fingerprints or screen lock changed, so this phone's key was erased. Unlock with your "
                +(recovery?"Recovery Key file":"passphrase")+", then set up phone unlock again.");
        }
    }
    private Key key()throws GeneralSecurityException,IOException{
        KeyStore ks=KeyStore.getInstance(STORE);ks.load(null);
        return ks.getKey(ALIAS,null);
    }
    void save(byte[] blob)throws IOException{
        File tmp=new File(file.getPath()+".tmp");
        try{
            try(FileOutputStream out=new FileOutputStream(tmp)){out.write(blob);out.getFD().sync();}
            if(!tmp.renameTo(file)||!MessageDigest.isEqual(blob,load()))
                throw new Vault.Problem("F41 · Could not save this phone's key. Check free space.");
        }finally{tmp.delete();}
    }
}
