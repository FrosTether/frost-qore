package dev.finux.qoin;

import android.app.Activity;
import android.app.AlertDialog;
import android.os.*;
import android.view.*;
import android.graphics.*;
import android.graphics.drawable.GradientDrawable;
import android.widget.*;
import android.content.*;
import android.content.ClipboardManager;
import android.hardware.biometrics.BiometricPrompt;
import android.hardware.biometrics.BiometricManager.Authenticators;
import android.net.Uri;
import android.text.*;
import android.media.*;
import java.io.*;
import java.util.Arrays;
import java.util.concurrent.*;
import java.nio.*;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import javax.crypto.Cipher;

public final class MainActivity extends Activity {
    private static final ExecutorService IO=Executors.newSingleThreadExecutor(r -> new Thread(null, r, "Frost-qore", 8388608L));
    private static final int SAVE_LOCAL=12,SAVE=13, IMPORT=14, CHECK=15;
    /** Modes that use the phone key, and the two Recovery Key file requests. */
    private static final int PHONE_CREATE=20, PHONE_OPEN=21, PHONE_ENROLL=22, SAVE_KEY=23, PICK_KEY=24, SAVE_ACCOUNT=25;
    /** Copies a wallet without a passphrase still needs before its address is shown. */
    private static final int NEED_KEY=1, NEED_BACKUP=2;
    private static final int FG=0xfff2f7fb, DIM=0xffafc3cf, CYAN=0xff47edfa, GOLD=0xffffc174, PANEL=0xff101b23;
    private LinearLayout page;
    private Vault vault;
    private PhoneKey phone;
    private CancellationSignal prompt;
    /** Work that needs the app in front again after a file picker closes. */
    private Runnable resumed;
    /** The form a Recovery Key file was picked for. */
    private int keyMode=-1;
    private Uri keyUri;
    private String primary;
    private EditText first,again;
    private AudioTrack sound;
    private boolean busy, active;
    private int epoch;
    /** Token of a pending FrostWeaver request for the public address, or null. */
    private String weaver;
    private final Handler handler=new Handler(Looper.getMainLooper());
    private final Runnable expire=()->home("Locked after inactivity.");
    @Override public void onCreate(Bundle b){
        super.onCreate(b);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        getWindow().setStatusBarColor(Color.BLACK);
        getWindow().setNavigationBarColor(Color.BLACK);
        vault=new Vault(getNoBackupFilesDir());
        phone=new PhoneKey(this,getNoBackupFilesDir());
        ask(getIntent());
        home("");
    }
    @Override protected void onNewIntent(Intent i){super.onNewIntent(i);setIntent(i);ask(i);if(!busy)home("");}
    void ask(Intent i){
        if(i==null || !"dev.finux.qoin.CONNECT".equals(i.getAction()))return;
        String t=i.getStringExtra("token");
        i.setAction(Intent.ACTION_MAIN);
        weaver=t!=null && t.matches("[0-9a-f]{32}")?t:null;
    }
    /** Send the public lock, and nothing else, straight to FrostWeaver. */
    void share(){
        Intent i=new Intent("dev.finux.qoin.CONNECT").setClassName("dev.finux.qoin.weaver","dev.finux.qoin.weaver.MainActivity");
        i.putExtra("token",weaver).putExtra("lock",primary);
        weaver=null;
        try{startActivity(i);}catch(ActivityNotFoundException e){home("FrostWeaver isn't installed.");}
    }
    @Override protected void onResume(){
        super.onResume();active=true;
        Runnable next=resumed;resumed=null;
        if(next!=null)next.run();
    }
    @Override protected void onPause(){
        if(prompt!=null)prompt.cancel();
        active=false; epoch++; stopTone(); clear(); primary=null;
        handler.removeCallbacks(expire);
        if(!busy)home("");
        super.onPause();
    }
    @Override public void onUserInteraction(){
        super.onUserInteraction();
        if(primary!=null || first!=null)timer();
    }
    void timer(){handler.removeCallbacks(expire);handler.postDelayed(expire,120000);}
    @Override public void onBackPressed(){
        if(busy)return;
        if(primary!=null || first!=null)home("");else finish();
    }
    void clear(){
        if(first!=null)first.getText().clear();
        if(again!=null)again.getText().clear();
        first=null;again=null;
    }
    int dp(float n){return Math.round(n*getResources().getDisplayMetrics().density);}
    GradientDrawable box(int color,int stroke){
        GradientDrawable g=new GradientDrawable();g.setColor(color);g.setCornerRadius(dp(16));
        if(stroke!=0)g.setStroke(dp(1),stroke);
        return g;
    }
    void add(View v,int top){
        LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(-1,-2);
        p.topMargin=dp(top);page.addView(v,p);
    }
    TextView txt(String s,int size,int color,int top){
        TextView t=new TextView(this);t.setText(s);t.setTextColor(color);t.setTextSize(size);
        t.setLineSpacing(dp(2),1);t.setSaveEnabled(false);add(t,top);return t;
    }
    void tag(String s){TextView t=txt(s,12,CYAN,21);t.setLetterSpacing(.11f);t.setTypeface(Typeface.DEFAULT_BOLD);}
    void title(String s){txt(s,29,FG,8).setTypeface(Typeface.DEFAULT_BOLD);}
    void note(String s){txt(s,16,DIM,9);}
    void action(String s,boolean accent,Runnable click){
        Button b=new Button(this);b.setText(s);b.setAllCaps(false);b.setTextSize(17);
        b.setTextColor(accent?Color.BLACK:FG);b.setBackground(box(accent?CYAN:PANEL,accent?0:0xff294351));
        b.setPadding(dp(14),dp(13),dp(14),dp(13));b.setMinHeight(dp(54));
        b.setFilterTouchesWhenObscured(true);b.setOnClickListener(v->{if(!busy)click.run();});add(b,13);
    }
    void start(){
        handler.removeCallbacks(expire);clear();stopTone();primary=null;
        ScrollView scroll=new ScrollView(this);scroll.setBackgroundColor(0xff03070b);
        scroll.setFitsSystemWindows(true);
        scroll.setOnApplyWindowInsetsListener((v,w)->{
            android.graphics.Insets i=w.getInsets(WindowInsets.Type.systemBars()|WindowInsets.Type.displayCutout());
            v.setPadding(i.left,i.top,i.right,i.bottom);return w;
        });
        page=new LinearLayout(this);page.setOrientation(LinearLayout.VERTICAL);
        page.setPadding(dp(23),dp(16),dp(23),dp(32));
        scroll.addView(page,new ScrollView.LayoutParams(-1,-2));setContentView(scroll);
        TextView word=txt("Qoin.me",23,FG,0);word.setTypeface(Typeface.DEFAULT_BOLD);
        word.setCompoundDrawablesWithIntrinsicBounds(getApplicationInfo().icon,0,0,0);
        word.setCompoundDrawablePadding(dp(9));word.setGravity(Gravity.CENTER_VERTICAL);
        TextView status=txt("MAINNET  1337   ·   PRE-LAUNCH   ·   OFFLINE",12,GOLD,12);
        status.setLetterSpacing(.05f);status.setTypeface(Typeface.DEFAULT_BOLD);
    }
    void nodeSettings(){
        start();
        title("FrostQore");
        SharedPreferences prefs=getSharedPreferences("node",MODE_PRIVATE);
        String selected=prefs.getString("preferred","Offline");
        txt("Preference: "+selected,19,CYAN,12);
        note("This wallet stays offline. Saving a preference does not start a node or enable future connections automatically.");
        java.io.File data=getFilesDir();
        String free=android.text.format.Formatter.formatFileSize(this,data.getUsableSpace());
        String total=android.text.format.Formatter.formatFileSize(this,data.getTotalSpace());
        tag("DEVICE STORAGE");
        txt(free+" available of "+total,18,FG,8);
        String[] modes={"Offline","Light","Pruned","Full"};
        String[] details={"Use local wallet and backup tools only.",
            "Ask a remote node for chain data. The operator may see your requests.",
            "Validate locally and discard older block data to save space.",
            "Validate locally and keep the full chain. Highest storage use."};
        for(int i=0;i<modes.length;i++){
            final String mode=modes[i];
            action(mode,mode.equals(selected),()->{
                prefs.edit().putString("preferred",mode).apply();
                nodeSettings();
            });
            note(details[i]);
        }
        action("Back to wallet",false,()->home(""));
    }
    void home(String msg){
        start();
        boolean exists=vault.vault.exists();
        if(!msg.isEmpty())txt(msg,16,GOLD,18);
        page.addView(new Signal(),new LinearLayout.LayoutParams(-1,dp(msg.isEmpty()?94:42)));
        if(weaver!=null)txt("FrostWeaver wants your public address so it can pay you. "+(exists?"Unlock your wallet to choose.":"Create or restore a wallet first."),16,GOLD,12);
        title("FrostQoin wallet");
        txt("voluntaryistj.qoin.me",19,CYAN,4);
        note("Local profile  ·  Name registration pending");
        if(exists){
            boolean ready=phone.exists();
            if(needs()!=0)txt("Setup isn't finished. Unlock and save your Recovery Key and backup. If this phone is lost first, the wallet is gone.",16,GOLD,12);
            if(ready)action("Unlock with this phone",true,()->usePhone(PHONE_OPEN,null,null));
            action("Unlock wallet",!ready,()->form(0,null));
            if(!ready)action("Set up phone unlock",false,()->form(PHONE_ENROLL,null));
            action("Verify a backup",false,()->picker(CHECK));
            note("Keep a verified .qme backup before removing the app or clearing its data.");
        }else{
            note("Create a wallet and signed birth record on this phone. No funds or live registration.");
            action("Create with this phone",true,()->usePhone(PHONE_CREATE,null,null));
            note("No passphrase, seed words or account. Your fingerprint or screen lock opens it, and a Recovery Key file brings it back if you lose the phone.");
            action("Create with a passphrase",false,()->form(1,null));
            action("Restore from Drive or device",false,()->picker(IMPORT));
        }
        action("FrostQore settings",false,this::nodeSettings);
        tag("FROSTNOTE   /   741 Hz");
        action("Play 4-second tone",false,this::tone);
        note("Optional sound. Start at low volume. Audio has no effect on your keys.");
    }
    class Signal extends View {
        Signal(){super(MainActivity.this);setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);}
        @Override protected void onDraw(Canvas c){
            float w=getWidth(),h=getHeight();Paint p=new Paint(Paint.ANTI_ALIAS_FLAG);
            p.setStyle(Paint.Style.STROKE);p.setStrokeWidth(dp(1));
            for(int k=0;k<13;k++){
                Path path=new Path();
                for(int i=0;i<=240;i++){
                    double u=i/240., a=Math.sin(Math.PI*u);
                    float y=(float)(h*(.5+a*a*(.37*Math.sin(20*u+k*.24)+.07*Math.sin(45*u-k*.2))));
                    if(i==0) path.moveTo(0,y);else path.lineTo(w*i/240,y);
                }
                p.setColor(k==6?GOLD:CYAN);p.setAlpha(k==6?245:54+k*11);c.drawPath(path,p);
            }
        }
    }
    EditText password(String hint){
        EditText e=new EditText(this);e.setHint(hint);e.setSingleLine(true);e.setTextSize(17);
        e.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_PASSWORD|InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        e.setImeOptions(android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING|android.view.inputmethod.EditorInfo.IME_ACTION_DONE);
        e.setSaveEnabled(false);e.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        e.setFilters(new InputFilter[]{new InputFilter.LengthFilter(256)});
        e.setTextColor(FG);e.setHintTextColor(DIM);e.setBackground(box(PANEL,0xff446270));
        e.setPadding(dp(16),dp(17),dp(16),dp(17));add(e,14);return e;
    }
    static byte[] encode(Editable value){
        ByteBuffer b=StandardCharsets.UTF_8.encode(CharBuffer.wrap(value));
        byte[] out=new byte[b.remaining()]; b.get(out);
        if(b.hasArray())Arrays.fill(b.array(),(byte)0);
        return out;
    }
    void form(int mode,Uri uri){
        start();timer();
        boolean create=mode==1;
        title(create?"Protect your keys":mode==IMPORT?"Restore wallet":mode==CHECK?"Verify backup":mode==PHONE_ENROLL?"Set up phone unlock":"Unlock wallet");
        note(create?"Use at least 16 characters. Choose a long, unique passphrase and keep it separate from the backup. There is no reset.":"Enter your passphrase, or use the Recovery Key file if you made this wallet without one.");
        first=password("Passphrase");
        if(create)again=password("Repeat passphrase");
        TextView error=txt("",15,GOLD,6);
        action(create?"Generate keys":mode==IMPORT?"Restore":mode==CHECK?"Verify backup":mode==PHONE_ENROLL?"Continue":"Unlock",true,()->{
            if(first.length()<16 || TextUtils.getTrimmedLength(first.getText())<16){error.setText("Use at least 16 characters, excluding outer spaces.");return;}
            if(create && !TextUtils.equals(first.getText(),again.getText())){error.setText("The passphrases differ. Try again.");return;}
            byte[] pass=encode(first.getText());
            run(mode,uri,pass,null);
        });
        if(!create)action("Use Recovery Key file",false,()->{keyMode=mode;keyUri=uri;picker(PICK_KEY);});
        action("Cancel",false,()->home(""));
        if(create)note("After creation, save your encrypted backup and verify it by selecting the saved file.");
    }
    void picker(int op){
        try{
            boolean save=op==SAVE||op==SAVE_LOCAL||op==SAVE_KEY||op==SAVE_ACCOUNT;
            Intent i=new Intent(save?Intent.ACTION_CREATE_DOCUMENT:Intent.ACTION_OPEN_DOCUMENT);
            i.addCategory(Intent.CATEGORY_OPENABLE);i.setType(save?"application/octet-stream":"*/*");
            // Keep the Recovery Key off cloud drives, where the backup may sit.
            if(op==SAVE_LOCAL||op==SAVE_KEY)i.putExtra(Intent.EXTRA_LOCAL_ONLY,true);
            if(save)i.putExtra(Intent.EXTRA_TITLE,"FrostQoin-"+primary.substring(0,8)+(op==SAVE_KEY?".qkey":op==SAVE_ACCOUNT?".qacct":".qme"));
            startActivityForResult(i,op);
        }catch(Exception e){home("No compatible document picker was found.");}
    }
    @Override protected void onActivityResult(int op,int result,Intent data){
        super.onActivityResult(op,result,data);
        if(result!=RESULT_OK||data==null||data.getData()==null){home("File selection cancelled.");return;}
        Uri u=data.getData();
        if(!"content".equals(u.getScheme())){home("Choose a document in Files or Drive.");return;}
        if(op==SAVE||op==SAVE_LOCAL)run(SAVE,u,null,null);
        else if(op==SAVE_KEY||op==SAVE_ACCOUNT)resumed=()->usePhone(op,u,null);
        else if(op==PICK_KEY){
            int mode=keyMode;Uri target=keyUri;keyMode=-1;keyUri=null;
            if(mode<0)home("Start again, then choose your Recovery Key file.");
            else run(mode,target,null,u);
        }
        else if(op==CHECK||op==IMPORT)resumed=()->inspect(op,u);
    }
    /** An account backup carries its own key. Anything else needs a passphrase or Recovery Key. */
    void inspect(int op,Uri uri){
        busy=true;int ticket=epoch;start();
        title("Reading backup…");
        IO.execute(()->{
            boolean found=false;String problem=null;
            try{found=KeyFile.isBundle(getContentResolver().openInputStream(uri));}
            catch(Vault.Problem e){problem=e.getMessage();}
            catch(Exception e){problem="Could not read that file. Try a local copy.";}
            final boolean bundle=found;final String err=problem;
            runOnUiThread(()->{
                if(err!=null||ticket!=epoch||!active){failed(err!=null?err:"Locked.");return;}
                busy=false;
                if(bundle)run(op,uri,null,null);else form(op,uri);
            });
        });
    }
    int needs(){return getSharedPreferences("phone",MODE_PRIVATE).getInt("needs",0);}
    void needs(int value){getSharedPreferences("phone",MODE_PRIVATE).edit().putInt("needs",value).commit();}
    void failed(String problem){busy=false;if(!isDestroyed()&&!isFinishing())home(problem);}

    /**
     * Ask for a fingerprint or screen lock, then use the phone key once.
     * secret is only for PHONE_ENROLL, and is wiped here.
     */
    void usePhone(int mode,Uri uri,byte[] secret){
        busy=true;int ticket=epoch;start();
        title("Confirm it's you");
        IO.execute(()->{
            String problem=null;Cipher made=null;byte[] sealed=null;byte how=0;
            try{
                if(mode==PHONE_CREATE||mode==PHONE_ENROLL){
                    if(mode==PHONE_CREATE&&vault.vault.exists())throw new Vault.Problem("Wallet already present. Unlock it to continue.");
                    how=phone.method();made=phone.sealer(how);
                }else{sealed=phone.load();how=sealed[8];made=phone.opener(sealed);}
            }catch(Vault.Problem e){problem=e.getMessage();}
            catch(Exception e){problem="F42 · This phone's key store did not respond. Try again, or use your Recovery Key or passphrase.";}
            final String err=problem;final Cipher cipher=made;final byte[] blob=sealed;final byte method=how;
            runOnUiThread(()->{
                if(err!=null||ticket!=epoch||!active){wipe(secret);failed(err!=null?err:"Locked.");return;}
                BiometricPrompt.Builder b=new BiometricPrompt.Builder(this).setTitle("Qoin.me")
                    .setSubtitle(mode==PHONE_CREATE?"Create your wallet key":mode==PHONE_ENROLL?"Turn on phone unlock":mode==SAVE_KEY?"Save your Recovery Key":mode==SAVE_ACCOUNT?"Save an account backup":"Unlock your wallet");
                if(method==KeyFile.BIOMETRIC)b.setAllowedAuthenticators(Authenticators.BIOMETRIC_STRONG)
                    .setNegativeButton("Cancel",getMainExecutor(),(d,w)->{wipe(secret);failed("Cancelled.");});
                else b.setAllowedAuthenticators(Authenticators.DEVICE_CREDENTIAL);
                prompt=new CancellationSignal();
                b.build().authenticate(new BiometricPrompt.CryptoObject(cipher),prompt,getMainExecutor(),new BiometricPrompt.AuthenticationCallback(){
                    @Override public void onAuthenticationError(int code,CharSequence text){prompt=null;wipe(secret);failed("Not confirmed. "+text);}
                    @Override public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult r){
                        prompt=null;finishPhone(mode,uri,secret,r.getCryptoObject().getCipher(),method,blob,ticket);
                    }
                });
            });
        });
    }
    static void wipe(byte[] b){if(b!=null)Arrays.fill(b,(byte)0);}
    void finishPhone(int mode,Uri uri,byte[] given,Cipher cipher,byte method,byte[] blob,int ticket){
        start();
        title(mode==PHONE_CREATE?"Creating keys…":mode==SAVE_KEY?"Saving Recovery Key…":mode==SAVE_ACCOUNT?"Saving account backup…":"Checking keys…");
        note("Keep Qoin.me open. This may take a few seconds.");
        IO.execute(()->{
            String problem=null;String[] locks=null;byte[] secret=given;
            try{
                if(mode==PHONE_CREATE){
                    secret=KeyFile.create();
                    // The sealed copy goes first, so a wallet can never exist without a way in.
                    phone.save(KeyFile.seal(cipher,method,secret));
                    needs(NEED_KEY|NEED_BACKUP);
                    try{locks=vault.create(secret);}
                    finally{if(!vault.vault.exists()){phone.forget();needs(0);}}
                }else if(mode==PHONE_ENROLL)phone.save(KeyFile.seal(cipher,method,secret));
                else{
                    secret=KeyFile.open(cipher,blob);
                    if(mode==PHONE_OPEN)locks=vault.open(secret);
                    else if(mode==SAVE_ACCOUNT){
                        byte[] all=KeyFile.bundle(secret,vault.load());
                        try{
                            try(OutputStream out=getContentResolver().openOutputStream(uri,"w")){
                                if(out==null)throw new IOException();
                                out.write(all);out.flush();
                            }
                            byte[][] back=KeyFile.unbundle(getContentResolver().openInputStream(uri));
                            boolean same=MessageDigest.isEqual(secret,back[0])&&MessageDigest.isEqual(vault.load(),back[1]);
                            wipe(back[0]);
                            if(!same)throw new IOException();
                        }finally{wipe(all);}
                    }
                    else{
                        if(!KeyFile.valid(secret))throw new Vault.Problem("This wallet uses your passphrase, so it has no Recovery Key.");
                        try(OutputStream out=getContentResolver().openOutputStream(uri,"w")){
                            if(out==null)throw new IOException();
                            out.write(secret);out.write('\n');out.flush();
                        }
                        byte[] back=KeyFile.read(getContentResolver().openInputStream(uri));
                        boolean same=MessageDigest.isEqual(secret,back);wipe(back);
                        if(!same)throw new IOException();
                        needs(needs()&~NEED_KEY);
                    }
                }
            }catch(Vault.Problem e){problem=e.getMessage();}
            catch(OutOfMemoryError e){problem="F30 · Insufficient memory. Close other apps, then try again.";}
            catch(Exception e){
                android.util.Log.w("Qoin.me","phone key step "+mode,e);
                problem=mode==SAVE_ACCOUNT?"Could not confirm the account backup. Check it in your account, then save it again.":mode==SAVE_KEY?"Could not confirm the saved Recovery Key. Save it again somewhere else.":"F43 · This phone's key could not be used. Try again, or use your Recovery Key or passphrase.";
            }finally{wipe(secret);}
            final String err=problem;final String[] result=locks;
            runOnUiThread(()->{
                busy=false;
                if(isDestroyed()||isFinishing())return;
                if(err!=null)home(err);
                else if(ticket!=epoch||!active)home("Locked. Check the wallet before continuing.");
                else if(mode==PHONE_ENROLL)home("Phone unlock is on.");
                else if(mode==SAVE_ACCOUNT)home("Account backup saved and read back. To undo it, delete the .qacct file and empty that account's trash.");
                else if(mode==SAVE_KEY)home(needs()==0?"Recovery Key saved and read back. Keep it apart from the .qme backup.":"Recovery Key saved and read back. Unlock again to save your backup.");
                else details(result,mode==PHONE_CREATE?1:0);
            });
        });
    }
    /** key, when set, is a Recovery Key file to read in place of a typed passphrase. */
    void run(int mode,Uri uri,byte[] typed,Uri key){
        busy=true;int ticket=epoch;start();
        title(mode==SAVE?"Saving backup…":mode==1?"Creating keys…":"Checking keys…");
        note("Keep Qoin.me open. This may take a few seconds.");
        IO.execute(()->{
            String[] locks=null;
            String problem=null;
            byte[] pass=typed;
            boolean keep=false;
            try {
                if(key!=null)pass=KeyFile.read(getContentResolver().openInputStream(key));
                if(mode==SAVE){
                    byte[] encrypted=vault.load();
                    try(OutputStream out=getContentResolver().openOutputStream(uri,"w")){
                        if(out==null) throw new IOException();
                        out.write(encrypted);out.flush();
                    }
                    if(!MessageDigest.isEqual(encrypted,Vault.read(getContentResolver().openInputStream(uri))))throw new IOException();
                    needs(needs()&~NEED_BACKUP);
                }else if(mode==1)locks=vault.create(pass);
                else if(mode==0||mode==PHONE_ENROLL){locks=vault.open(pass);keep=mode==PHONE_ENROLL;}
                else if(pass==null){
                    byte[][] both=KeyFile.unbundle(getContentResolver().openInputStream(uri));
                    pass=both[0];
                    locks=vault.importOrVerify(new ByteArrayInputStream(both[1]),pass,mode==CHECK);
                }else locks=vault.importOrVerify(getContentResolver().openInputStream(uri),pass,mode==CHECK);
            }catch(Vault.Problem e){
                problem=e.getMessage();
            }catch(OutOfMemoryError e){
                problem="F30 · Insufficient memory. Close other apps, then try again.";
            }catch(Exception e){
                problem=mode==SAVE?"Could not confirm the saved copy. Select the saved file to verify it, or save a fresh copy locally.":mode==1?"F31 · Creation interrupted. Check for an existing wallet before retrying.":mode==CHECK?"Verification failed. Check the file and passphrase.":mode==IMPORT?"Restore failed. Select an original mainnet .qme file and check the passphrase.":"Unlock failed. Check the passphrase and wallet file.";
            }finally{if(!keep)wipe(pass);}
            final byte[] kept=keep?pass:null;
            final String err=problem;
            final String[] result=locks;
            runOnUiThread(()->{
                busy=false;
                if(isDestroyed()||isFinishing()){wipe(kept);return;}
                if(ticket!=epoch || !active){wipe(kept);home("Locked. Check the wallet before continuing.");return;}
                if(err!=null)home(err);
                else if(mode==SAVE)home("Saved and read back. Tap Verify a backup and select the saved .qme file.");
                else if(kept!=null)usePhone(PHONE_ENROLL,null,kept);
                else details(result,mode);
            });
        });
    }
    void details(String[] locks,int mode){
        start();primary=locks[0];timer();
        if(needs()!=0&&phone.holdsRecoveryKey()){finishSetup();return;}
        title(mode==CHECK?"Backup verified":mode==IMPORT?"Wallet restored":mode==1?"Wallet created":"FrostQoin wallet");
        if(weaver!=null){
            note("FrostWeaver wants to pay your mining rewards to this wallet. It gets your public address only, never your keys.");
            action("Share my address with FrostWeaver",true,this::share);
            action("Don't share",false,()->{weaver=null;details(locks,mode);});
        }
        if(mode==CHECK)note("The file matches this wallet. All encrypted keys were verified.");
        else if(mode==1)note("Save a backup now. Uninstalling without one can permanently erase your keys.");
        if(locks.length==6){
            tag("QNA   /   LOCAL BIRTH RECORD");
            TextView q=txt(locks[5],15,CYAN,6);q.setTypeface(Typeface.MONOSPACE);q.setTextIsSelectable(true);
            note("Birth and voice signatures verified locally. IceLynx registration is pending.");
        }else{
            tag("ORIGINAL WALLET");
            note("Earlier format restored. No QNA birth record is attached.");
        }
        action("Back up to Google Drive",true,()->picker(SAVE));
        note("Choose Drive in the file picker. Check the upload in Drive, then verify your .qme file. Keep a second copy offline.");
        action("Save on this device",false,()->picker(SAVE_LOCAL));
        if(phone.holdsRecoveryKey()){
            action("Save Recovery Key",false,()->picker(SAVE_KEY));
            action("Back up to an account (optional)",false,this::accountBackup);
        }
        action("Verify a backup",false,()->picker(CHECK));
        tag("FIRST PAYOUT   /   PUBLIC LOCK");
        TextView lock=txt(primary,16,FG,9);lock.setTypeface(Typeface.MONOSPACE);
        lock.setTextIsSelectable(true);lock.setBackground(box(PANEL,0));lock.setPadding(dp(13),dp(13),dp(13),dp(13));
        note("Balance comes from a FrostQore node you choose. Sending and name registration are not in the app yet.");
        final TextView shown=txt("",15,DIM,6);
        action("Check balance",false,()->askNode(shown));
        action("Copy public identifier",false,()->{
            ClipboardManager cm=getSystemService(ClipboardManager.class);
            cm.setPrimaryClip(ClipData.newPlainText("Qoin.me public identifier","QME1:M:1337:"+primary));
        });
        ImageView img=new ImageView(this);
        img.setContentDescription("QR for public identifier only");
        Bitmap bitmap=Bitmap.createBitmap(410,410,Bitmap.Config.ARGB_8888);
        Canvas canvas=new Canvas(bitmap);canvas.drawColor(Color.WHITE);Paint ink=new Paint();ink.setColor(Color.BLACK);
        boolean[][] m=new Code(primary).grid;
        for(int y=0;y<33;y++)for(int x=0;x<33;x++)if(m[y][x])
            canvas.drawRect(40+10*x,40+10*y,50+10*x,50+10*y,ink);
        img.setImageBitmap(bitmap);img.setAdjustViewBounds(true);
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(dp(210),dp(210));lp.gravity=Gravity.CENTER_HORIZONTAL;lp.topMargin=dp(18);
        page.addView(img,lp);
        tag("RESERVE KEYS");
        note("Next receive   ·   "+locks[1].substring(0,16)+"…\nChange   ·   "+locks[2].substring(0,16)+"…");
        if(locks.length==6) {
            tag("QNA   /   KEY IDENTIFIERS");
            note("Birth   ·   "+locks[3].substring(0,16)+"…\nVoice   ·   "+locks[4].substring(0,16)+"…");
            note("All five keys share this encrypted backup. Keep your passphrase or Recovery Key separate.");
        }
        action("Lock wallet",false,()->home(""));
    }
    /** Losing the phone now would lose the wallet, so no address is shown until both copies exist. */
    void finishSetup(){
        title("Finish setup");
        note("Your key lives in this phone. To get the wallet back if the phone is lost, reset or its fingerprints change, you need both files below. Keep them in different places. Anyone with both can open the wallet.");
        boolean key=(needs()&NEED_KEY)!=0,copy=(needs()&NEED_BACKUP)!=0;
        if(key)action("Save Recovery Key",true,()->picker(SAVE_KEY));
        else note("✓ Recovery Key saved");
        note("A small .qkey file for a USB stick, SD card or printout. Move it off this phone. Don't put it in the same drive as the backup.");
        if(copy){
            action("Save backup to Google Drive",!key,()->picker(SAVE));
            action("Save backup on this device",false,()->picker(SAVE_LOCAL));
        }else note("✓ Backup saved");
        note("The .qme backup is encrypted, so a cloud drive can't read it without the Recovery Key.");
        action("Lock wallet",false,()->home(""));
    }
    /** Off unless chosen. Sign-in happens in the storage app, so Qoin.me never sees the account. */
    void accountBackup(){
        String lock=primary;
        start();primary=lock;timer();
        title("Account backup");
        note("This is optional. It saves one file to Google Drive or any other storage app on this phone. If you lose the phone, sign in to that account on a new one and pick the file. You won't need your other two files.");
        txt("Anyone who gets into that account can open this wallet, and so can the company that runs it. Turn on two-step sign-in there first.",16,GOLD,14);
        note("Your fingerprint or screen lock still opens the wallet on this phone. Keep your Recovery Key and .qme backup too, in case you lose the account.");
        action("Choose where to save",true,()->picker(SAVE_ACCOUNT));
        action("Not now",false,()->home(""));
    }
    void askNode(TextView shown){
        final SharedPreferences prefs=getSharedPreferences("node",MODE_PRIVATE);
        final EditText field=new EditText(this);
        field.setSingleLine(true);field.setHint("node.example.com:47101");
        field.setText(prefs.getString("address",""));
        new AlertDialog.Builder(this).setTitle("FrostQore node (HOST:PORT)").setView(field)
            .setNegativeButton("Cancel",null)
            .setPositiveButton("Check",(d,w)->{
                final String target=field.getText().toString().trim();
                prefs.edit().putString("address",target).apply();
                final String lock=primary;
                final int ticket=epoch;
                shown.setText("Asking "+target+"…");
                IO.execute(()->{
                    String line;
                    try{
                        String[] r=Node.balance(target,lock);
                        line=r[0]+" QOIN available, "+r[1]+" maturing\n"+r[2]+" · height "+r[3];
                    }catch(IOException e){
                        line="Could not read the balance: "+(e.getMessage()==null?"no reply":e.getMessage());
                    }
                    final String text=line;
                    runOnUiThread(()->{if(ticket==epoch && primary!=null)shown.setText(text);});
                });
            }).show();
    }
    void stopTone(){if(sound!=null){try{sound.stop();}catch(Exception ignored){}sound.release();sound=null;}}
    void tone(){
        stopTone();
        try{
            int frames=48000*4;short[] pcm=new short[frames*2];
            for(int i=0;i<frames;i++){
                double x=i*2*Math.PI/48000., v=1300*Math.min(1,Math.min(i,frames-1-i)/9600.);
                pcm[i*2]=(short)(v*Math.sin(741*x));pcm[i*2+1]=(short)(v*Math.sin(745*x));
            }
            sound=new AudioTrack.Builder().setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).build())
                .setAudioFormat(new AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(48000).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build())
                .setBufferSizeInBytes(pcm.length*2).setTransferMode(AudioTrack.MODE_STATIC).build();
            sound.write(pcm,0,pcm.length);sound.play();
            AudioTrack t=sound;handler.postDelayed(()->{if(sound==t)stopTone();},4200);
        }catch(Exception e){stopTone();Toast.makeText(this,"Audio unavailable",Toast.LENGTH_SHORT).show();}
    }
    @Override public void onDestroy(){handler.removeCallbacksAndMessages(null);stopTone();super.onDestroy();}
}
