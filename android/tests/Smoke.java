package dev.finux.qoin;
import android.app.*;
import android.content.*;
import android.net.Uri;
import android.provider.MediaStore;
import android.os.Bundle;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.util.*;

public final class Smoke extends Instrumentation {
    @Override public void onCreate(Bundle opts){super.onCreate(opts);start();}
    static void views(View v, List<View> all){
        all.add(v);
        if(v instanceof ViewGroup){
            ViewGroup g=(ViewGroup)v;
            for(int i=0;i<g.getChildCount();i++)views(g.getChildAt(i),all);
        }
    }
    static View find(Activity a,String label){
        ArrayList<View> all=new ArrayList<>();
        views(a.getWindow().getDecorView(),all);
        for(View v:all)if(v instanceof TextView && label.contentEquals(((TextView)v).getText()))return v;
        return null;
    }
    void tap(Activity a,String label){
        final boolean[] ok={false};
        runOnMainSync(()->{View v=find(a,label);if(v!=null)ok[0]=v.performClick();});
        if(!ok[0])throw new AssertionError("button "+label);
    }
    void waitFor(Activity a,String label)throws Exception{
        for(int i=0;i<300;i++){
            boolean[] found={false};
            runOnMainSync(()->found[0]=find(a,label)!=null);
            if(found[0])return;
            Thread.sleep(200);
        }
        StringBuilder seen=new StringBuilder();
        runOnMainSync(()->{
            ArrayList<View> all=new ArrayList<>();views(a.getWindow().getDecorView(),all);
            for(View v:all)if(v instanceof TextView&&!(v instanceof EditText))seen.append(" | ").append(((TextView)v).getText());
        });
        throw new AssertionError("missing "+label+", focus "+a.hasWindowFocus()+", saw"+seen.substring(0,Math.min(500,seen.length())));
    }
    /** True once the system prompt's PIN field is on screen and has the cursor. */
    boolean pinField(){
        android.view.accessibility.AccessibilityNodeInfo n=getUiAutomation().findFocus(android.view.accessibility.AccessibilityNodeInfo.FOCUS_INPUT);
        return n!=null&&n.isPassword()&&"com.android.systemui".contentEquals(n.getPackageName());
    }
    /**
     * Types the PIN that emulator.sh set. The prompt takes focus before its PIN field is ready,
     * and keys typed before that are lost, so wait for the field and check that the prompt closed.
     */
    void confirm(Activity a)throws Exception{
        for(int i=0;i<150&&a.hasWindowFocus();i++)Thread.sleep(200);
        if(a.hasWindowFocus())throw new AssertionError("no system prompt");
        for(int t=0;t<3;t++){
            for(int i=0;i<150&&!pinField()&&!a.hasWindowFocus();i++)Thread.sleep(200);
            if(a.hasWindowFocus())return;
            Thread.sleep(500);
            shell("input text 1337");
            shell("input keyevent 66");
            for(int i=0;i<50&&!a.hasWindowFocus();i++)Thread.sleep(200);
        }
        if(!a.hasWindowFocus())throw new AssertionError("system prompt still open, PIN field "+pinField());
    }
    void shell(String command)throws Exception{
        try(InputStream in=new android.os.ParcelFileDescriptor.AutoCloseInputStream(getUiAutomation().executeShellCommand(command))){
            while(in.read()!=-1);
        }
    }
    /** Answers the next file picker with this document. */
    ActivityMonitor pick(String action,Uri document)throws Exception{
        IntentFilter f=new IntentFilter(action);
        f.addCategory(Intent.CATEGORY_OPENABLE);f.addDataType("*/*");
        return addMonitor(f,new ActivityResult(Activity.RESULT_OK,new Intent().setData(document)),true);
    }
    Uri document(String name)throws Exception{
        ContentValues v=new ContentValues();
        v.put(MediaStore.MediaColumns.DISPLAY_NAME,name);
        v.put(MediaStore.MediaColumns.MIME_TYPE,"application/octet-stream");
        ContentResolver files=getTargetContext().getContentResolver();
        Uri made=files.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI,v);
        // A media scan drops entries that have no file yet. The real picker hands over an existing file.
        files.openOutputStream(made,"w").close();
        shell("content call --uri content://media --method scan_volume --arg external_primary");
        return made;
    }
    void phoneKey(Activity a)throws Exception{
        File dir=getTargetContext().getNoBackupFilesDir();
        if(!new File(dir,"genesis.qme").delete())throw new AssertionError("old wallet");
        runOnMainSync(()->((MainActivity)a).home(""));
        Uri key=document("smoke.qkey"),backup=document("smoke.qme");

        tap(a,"Create with this phone");
        confirm(a);
        waitFor(a,"Finish setup");
        boolean[] early={false};
        runOnMainSync(()->early[0]=find(a,"Copy public identifier")!=null);
        if(early[0])throw new AssertionError("address shown before copies exist");

        ActivityMonitor m=pick(Intent.ACTION_CREATE_DOCUMENT,key);
        tap(a,"Save Recovery Key");
        confirm(a);
        waitFor(a,"Recovery Key saved and read back. Unlock again to save your backup.");
        removeMonitor(m);

        tap(a,"Unlock with this phone");
        confirm(a);
        waitFor(a,"✓ Recovery Key saved");
        m=pick(Intent.ACTION_CREATE_DOCUMENT,backup);
        tap(a,"Save backup on this device");
        waitFor(a,"Saved and read back. Tap Verify a backup and select the saved .qme file.");
        removeMonitor(m);

        // Lose the phone: the wallet, the sealed copy and the Keystore key all go.
        if(!new File(dir,"genesis.qme").delete())throw new AssertionError("wallet file");
        new PhoneKey(getTargetContext(),dir).forget();
        runOnMainSync(()->((MainActivity)a).home(""));
        m=pick(Intent.ACTION_OPEN_DOCUMENT,backup);
        tap(a,"Restore from Drive or device");
        waitFor(a,"Restore wallet");
        removeMonitor(m);
        m=pick(Intent.ACTION_OPEN_DOCUMENT,key);
        tap(a,"Use Recovery Key file");
        waitFor(a,"Wallet restored");
        tap(a,"Lock wallet");

        // Then put phone unlock back on.
        tap(a,"Set up phone unlock");
        tap(a,"Use Recovery Key file");
        confirm(a);
        waitFor(a,"Phone unlock is on.");
        removeMonitor(m);
        tap(a,"Unlock with this phone");
        confirm(a);
        waitFor(a,"QNA   /   LOCAL BIRTH RECORD");
    }
    @Override public void onStart(){
        Bundle report=new Bundle();
        try{
            // This class is only compiled into the short-lived emulator test APK.
            Flow.test(getTargetContext().getCacheDir());
            Flow.keyless(getTargetContext().getCacheDir());
            String token="0123456789abcdef0123456789abcdef";
            Activity a=startActivitySync(new Intent("dev.finux.qoin.CONNECT").setClass(getTargetContext(),MainActivity.class).putExtra("token",token).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            waitForIdleSync();
            tap(a,"FrostQore settings");
            waitFor(a,"Preference: Offline");
            for(String mode:new String[]{"Light","Pruned","Full","Offline"}){
                tap(a,mode);
                tap(a,"Back to wallet");
                tap(a,"FrostQore settings");
                waitFor(a,"Preference: "+mode);
            }
            tap(a,"Back to wallet");
            tap(a,"Create with a passphrase");
            String secret=UUID.randomUUID().toString();
            runOnMainSync(()->{
                ArrayList<View> all=new ArrayList<>();views(a.getWindow().getDecorView(),all);
                for(View v:all)if(v instanceof EditText)((EditText)v).setText(secret);
            });
            tap(a,"Generate keys");
            waitFor(a,"QNA   /   LOCAL BIRTH RECORD");
            // FrostWeaver gets the public address, and only after the owner agrees.
            ActivityMonitor weaver=addMonitor("dev.finux.qoin.weaver.MainActivity",null,true);
            if(weaver.getHits()!=0)throw new AssertionError("shared too early");
            tap(a,"Share my address with FrostWeaver");
            waitForIdleSync();
            if(weaver.getHits()!=1)throw new AssertionError("not shared");
            removeMonitor(weaver);
            tap(a,"Lock wallet");
            tap(a,"Unlock wallet");
            runOnMainSync(()->{
                ArrayList<View> all=new ArrayList<>();views(a.getWindow().getDecorView(),all);
                for(View v:all)if(v instanceof EditText)((EditText)v).setText(secret);
            });
            tap(a,"Unlock");
            waitFor(a,"QNA   /   LOCAL BIRTH RECORD");
            tap(a,"Lock wallet");
            phoneKey(a);
            report.putString("result","FROST_QNA_PASS");
            finish(Activity.RESULT_OK,report);
        }catch(Throwable t){
            report.putString("failure",t.getClass().getSimpleName()+(t instanceof AssertionError?" "+t.getMessage():""));
            finish(Activity.RESULT_CANCELED,report);
        }
    }
}
