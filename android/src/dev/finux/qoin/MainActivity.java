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
import android.net.Uri;
import android.text.*;
import android.media.*;
import java.io.*;
import java.util.Arrays;
import java.util.concurrent.*;
import java.nio.*;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;

public final class MainActivity extends Activity {
    private static final ExecutorService IO=Executors.newSingleThreadExecutor(r -> new Thread(null, r, "Frost-qore", 8388608L));
    private static final int SAVE_LOCAL=12,SAVE=13, IMPORT=14, CHECK=15;
    private static final int FG=0xfff2f7fb, DIM=0xffafc3cf, CYAN=0xff47edfa, GOLD=0xffffc174, PANEL=0xff101b23;
    private LinearLayout page;
    private Vault vault;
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
    @Override protected void onResume(){super.onResume();active=true;}
    @Override protected void onPause(){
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
            action("Unlock wallet",true,()->form(0,null));
            action("Verify a backup",false,()->picker(CHECK));
            note("Keep a verified .qme backup before removing the app or clearing its data.");
        }else{
            note("Create a wallet and signed birth record on this phone. No funds or live registration.");
            action("Create wallet + QNA",true,()->form(1,null));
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
        title(create?"Protect your keys":mode==IMPORT?"Restore wallet":mode==CHECK?"Verify backup":"Unlock wallet");
        note(create?"Use at least 16 characters. Choose a long, unique passphrase and keep it separate from the backup. There is no reset.":"Enter the passphrase you chose when you created this wallet.");
        first=password("Passphrase");
        if(create)again=password("Repeat passphrase");
        TextView error=txt("",15,GOLD,6);
        action(create?"Generate keys":mode==IMPORT?"Restore":mode==CHECK?"Verify backup":"Unlock",true,()->{
            if(first.length()<16 || TextUtils.getTrimmedLength(first.getText())<16){error.setText("Use at least 16 characters, excluding outer spaces.");return;}
            if(create && !TextUtils.equals(first.getText(),again.getText())){error.setText("The passphrases differ. Try again.");return;}
            byte[] pass=encode(first.getText());
            run(mode,uri,pass);
        });
        action("Cancel",false,()->home(""));
        if(create)note("After creation, save your encrypted backup and verify it by selecting the saved file.");
    }
    void picker(int op){
        try{
            Intent i=new Intent((op==SAVE||op==SAVE_LOCAL)?Intent.ACTION_CREATE_DOCUMENT:Intent.ACTION_OPEN_DOCUMENT);
            i.addCategory(Intent.CATEGORY_OPENABLE);i.setType((op==SAVE||op==SAVE_LOCAL)?"application/octet-stream":"*/*");
            if(op==SAVE_LOCAL)i.putExtra(Intent.EXTRA_LOCAL_ONLY,true);
            if(op==SAVE||op==SAVE_LOCAL)i.putExtra(Intent.EXTRA_TITLE,"FrostQoin-"+primary.substring(0,8)+".qme");
            startActivityForResult(i,op);
        }catch(Exception e){home("No compatible document picker was found.");}
    }
    @Override protected void onActivityResult(int op,int result,Intent data){
        super.onActivityResult(op,result,data);
        if(result!=RESULT_OK||data==null||data.getData()==null){home("File selection cancelled.");return;}
        Uri u=data.getData();
        if(!"content".equals(u.getScheme())){home("Choose a document in Files or Drive.");return;}
        if(op==SAVE||op==SAVE_LOCAL)run(op,u,null);
        else if(op==CHECK||op==IMPORT)form(op,u);
    }
    void run(int mode,Uri uri,byte[] pass){
        busy=true;int ticket=epoch;start();
        title(mode==SAVE?"Saving backup…":mode==1?"Creating keys…":"Checking keys…");
        note("Keep Qoin.me open. This may take a few seconds.");
        IO.execute(()->{
            String[] locks=null;
            String problem=null;
            try {
                if(mode==SAVE){
                    byte[] encrypted=vault.load();
                    try(OutputStream out=getContentResolver().openOutputStream(uri,"w")){
                        if(out==null) throw new IOException();
                        out.write(encrypted);out.flush();
                    }
                    if(!MessageDigest.isEqual(encrypted,Vault.read(getContentResolver().openInputStream(uri))))throw new IOException();
                }else if(mode==1)locks=vault.create(pass);
                else if(mode==0)locks=vault.open(pass);
                else locks=vault.importOrVerify(getContentResolver().openInputStream(uri),pass,mode==CHECK);
            }catch(Vault.Problem e){
                problem=e.getMessage();
            }catch(OutOfMemoryError e){
                problem="F30 · Insufficient memory. Close other apps, then try again.";
            }catch(Exception e){
                problem=mode==SAVE?"Could not confirm the saved copy. Select the saved file to verify it, or save a fresh copy locally.":mode==1?"F31 · Creation interrupted. Check for an existing wallet before retrying.":mode==CHECK?"Verification failed. Check the file and passphrase.":mode==IMPORT?"Restore failed. Select an original mainnet .qme file and check the passphrase.":"Unlock failed. Check the passphrase and wallet file.";
            }finally{if(pass!=null)Arrays.fill(pass,(byte)0);}
            final String err=problem;
            final String[] result=locks;
            runOnUiThread(()->{
                busy=false;
                if(isDestroyed()||isFinishing())return;
                if(ticket!=epoch || !active){home("Locked. Check the wallet before continuing.");return;}
                if(err!=null)home(err);
                else if(mode==SAVE)home("Saved and read back. Tap Verify a backup and select the saved .qme file.");
                else details(result,mode);
            });
        });
    }
    void details(String[] locks,int mode){
        start();primary=locks[0];timer();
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
            note("All five keys share this encrypted backup. Keep your passphrase separate.");
        }
        action("Lock wallet",false,()->home(""));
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
