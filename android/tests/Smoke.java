package dev.finux.qoin;
import android.app.*;
import android.content.Intent;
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
        throw new AssertionError("missing "+label);
    }
    @Override public void onStart(){
        Bundle report=new Bundle();
        try{
            // This class is only compiled into the short-lived emulator test APK.
            Flow.test(getTargetContext().getCacheDir());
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
            tap(a,"Create wallet + QNA");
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
            report.putString("result","FROST_QNA_PASS");
            finish(Activity.RESULT_OK,report);
        }catch(Throwable t){
            report.putString("failure",t.getClass().getSimpleName()+(t instanceof AssertionError?" "+t.getMessage():""));
            finish(Activity.RESULT_CANCELED,report);
        }
    }
}
