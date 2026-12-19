package tech.finux.qoinlocker.rc;
import android.app.*;
import android.content.*;
import android.os.Bundle;
import android.widget.*;
import android.view.WindowManager;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.Arrays;

public class Import extends Activity {
    static { System.loadLibrary("preview"); }
    static native int inspect(byte[] file, byte[] pass, byte[] id);
    TextView status;
    public void onCreate(Bundle b) {
        super.onCreate(b);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        LinearLayout panel=new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setPadding(48,150,48,48);
        status=new TextView(this);
        status.setTextSize(20);
        status.setTextIsSelectable(true);
        status.setText("QoinLocker RC • Watch-only\nOnly the public receive ID is stored. Test backups only.");
        Button pick=new Button(this);
        pick.setText("Import FrostMint backup");
        pick.setOnClickListener(v -> startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
            .setType("*/*").addCategory(Intent.CATEGORY_OPENABLE).putExtra(Intent.EXTRA_LOCAL_ONLY,true),7));
        panel.addView(status);
        panel.addView(pick);
        setContentView(panel);
    }
    protected void onActivityResult(int code,int result,Intent data){
        super.onActivityResult(code,result,data);
        if(code!=7 || result!=RESULT_OK || data==null || data.getData()==null)return;
        byte[] file;
        try(InputStream in=getContentResolver().openInputStream(data.getData())){
            ByteArrayOutputStream out=new ByteArrayOutputStream();
            byte[] buf=new byte[4131];
            while(out.size()<buf.length){
                int n=in.read(buf,0,buf.length-out.size());
                if(n<=0)break;
                out.write(buf,0,n);
            }
            file=out.toByteArray();
        } catch(Exception e){status.setText("Cannot read local backup");return;}
        String tag=new String(file,0,Math.min(8,file.length),StandardCharsets.US_ASCII);
        if(!tag.equals("FMQRC001") || file.length!=4130){
            status.setText(tag.equals("FMPROT01")?"FMPROT01 prototype cannot be imported on mainnet.":"Unsupported backup. Expected FMQRC001.");return;
        }
        EditText field=new EditText(this);
        field.setInputType(129);
        field.setImportantForAutofill(2);
        new AlertDialog.Builder(this).setTitle("Local passphrase").setView(field)
            .setNegativeButton("Cancel",null).setPositiveButton("Preview",(dialog,w)->{
                byte[] pass=field.getText().toString().getBytes(StandardCharsets.UTF_8);
                field.getText().clear();
                new Thread(()->{
                    byte[] id=new byte[32];
                    int rc=inspect(file,pass,id);
                    Arrays.fill(pass,(byte)0);
                    StringBuilder s=new StringBuilder();
                    for(byte x:id)s.append(String.format("%02x",x&255));
                    runOnUiThread(()->{
                        if(isFinishing()||isDestroyed())return;
                        if(rc!=0){status.setText("Wrong passphrase, network or damaged backup.");return;}
                        String owner=s.toString();
                        new AlertDialog.Builder(this).setTitle("QOIN mainnet RC • Watch-only")
                            .setMessage("Public receive ID\n"+owner).setNegativeButton("Cancel",null)
                            .setPositiveButton("Save ID",(d,i)->{
                                try {
                                    Files.write(new File(getFilesDir(),owner+".watch").toPath(),id,StandardOpenOption.CREATE_NEW);
                                    status.setText("Watch-only • QOIN RC\n"+owner);
                                }catch(IOException e){status.setText("Already saved or storage unavailable. Nothing overwritten.");}
                            }).show();
                    });
                }).start();
            }).show();
    }
}
