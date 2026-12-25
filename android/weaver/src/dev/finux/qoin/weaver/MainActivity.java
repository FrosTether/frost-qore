package dev.finux.qoin.weaver;

import android.app.Activity;
import android.content.SharedPreferences;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Bundle;
import android.text.InputType;
import android.view.Gravity;
import android.view.WindowManager;
import android.widget.*;
import dev.finux.qoin.Node;
import java.io.*;
import java.nio.charset.StandardCharsets;

/**
 * QoinWeaver: mines partial-work shares for a FrostQore node on a shared-reward
 * network. It runs the frostweaver share miner (bundled as a native binary)
 * while the app is open, and pays shares to the public lock the user enters.
 */
public final class MainActivity extends Activity {
    private static final int FG = 0xfff2f7fb, DIM = 0xffafc3cf, CYAN = 0xff00e5ff, ORANGE = 0xffff6d00, PANEL = 0xff080b10;
    private EditText node, lock, tone;
    private TextView status, log;
    private Button toggle;
    private volatile boolean running;
    private volatile Process current;
    private Thread worker;
    private int found;

    @Override public void onCreate(Bundle b) {
        super.onCreate(b);
        getWindow().setStatusBarColor(Color.BLACK);
        getWindow().setNavigationBarColor(Color.BLACK);
        SharedPreferences prefs = getSharedPreferences("weaver", MODE_PRIVATE);
        LinearLayout page = new LinearLayout(this);
        page.setOrientation(LinearLayout.VERTICAL);
        page.setPadding(dp(22), dp(28), dp(22), dp(22));
        page.setBackgroundColor(Color.BLACK);
        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(Color.BLACK);
        scroll.addView(page);
        setContentView(scroll);

        TextView title = text(page, "QoinWeaver", 30, CYAN);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        text(page, "Mines partial-work shares for FrostQoin. Shares from the last 12 blocks split 80% of each block reward; the miner who seals a block adds 20%.", 15, DIM);
        label(page, "NODE   /   HOST:PORT");
        node = field(page, prefs.getString("node", ""), "node.example.com:47101", InputType.TYPE_TEXT_VARIATION_URI);
        label(page, "PAYOUT   /   YOUR QOIN.ME PUBLIC LOCK");
        lock = field(page, prefs.getString("lock", ""), "64 hex characters from Qoin.me", InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        lock.setTypeface(Typeface.MONOSPACE);
        label(page, "SOLFEGGIO   /   THE TONE YOUR WALLET WAS MADE UNDER (OM-REHEARSAL)");
        tone = field(page, prefs.getString("tone", ""), "174 285 396 417 528 639 741 852 963 Hz", InputType.TYPE_CLASS_NUMBER);
        toggle = new Button(this);
        toggle.setAllCaps(false);
        toggle.setTextSize(17);
        toggle.setOnClickListener(v -> { if (running) stop(); else start(); });
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(56));
        lp.topMargin = dp(18);
        page.addView(toggle, lp);
        status = text(page, "", 15, ORANGE);
        log = text(page, "", 13, DIM);
        log.setTypeface(Typeface.MONOSPACE);
        paint();
    }

    @Override protected void onPause() { super.onPause(); stop(); }

    private void start() {
        final String target = node.getText().toString().trim();
        final String payout = lock.getText().toString().trim().toLowerCase();
        if (!payout.matches("[0-9a-f]{64}")) { status.setText("Enter the 64-character public lock from Qoin.me."); return; }
        if (target.isEmpty()) { status.setText("Enter the node as HOST:PORT."); return; }
        final String hz = tone.getText().toString().trim();
        if (!hz.isEmpty() && !java.util.Arrays.asList("174","285","396","417","528","639","741","852","963").contains(hz)) { status.setText("Enter one of the nine solfeggio tones, in Hz."); return; }
        getSharedPreferences("weaver", MODE_PRIVATE).edit().putString("node", target).putString("lock", payout).putString("tone", hz).apply();
        final File bin = new File(getApplicationInfo().nativeLibraryDir, "libfrostweaver.so");
        running = true;
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        paint();
        status.setText("Connecting to " + target + "…");
        worker = new Thread(() -> loop(bin, target, payout, hz), "QoinWeaver");
        worker.start();
    }

    private void stop() {
        running = false;
        Process p = current;
        if (p != null) p.destroy();
        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        runOnUiThread(this::paint);
    }

    private void loop(File bin, String target, String payout, String hz) {
        try {
            String[] s = Node.call(target, "status").split(" ");
            post("Node " + (s.length > 2 ? s[0] + " · height " + s[2] : "connected"), null);
            if (s.length > 0 && s[0].equals("OM-REHEARSAL") && hz.isEmpty()) {
                post("This node records each mint's solfeggio. Enter the tone your wallet was made under.", null);
                stop();
                return;
            }
            if (s.length > 0 && !s[0].startsWith("OM-")) {
                post("This node is on " + s[0] + ", which has no shares. Use an OM-REHEARSAL node.", null);
                stop();
                return;
            }
        } catch (IOException e) {
            post("Could not reach the node: " + e.getMessage(), null);
            stop();
            return;
        }
        while (running) {
            String out;
            int code;
            try {
                ProcessBuilder pb = hz.isEmpty() ? new ProcessBuilder(bin.getAbsolutePath(), target, payout, "--share") : new ProcessBuilder(bin.getAbsolutePath(), target, payout, "--share", hz);
                Process p = pb.redirectErrorStream(true).start();
                current = p;
                out = read(p.getInputStream());
                code = p.waitFor();
            } catch (Exception e) {
                out = String.valueOf(e.getMessage());
                code = -1;
            } finally {
                current = null;
            }
            if (!running) break;
            if (code == 0) {
                found++;
                post("Shares sent: " + found, out);
            } else {
                post(null, out.isEmpty() ? "miner stopped (" + code + ")" : out);
                if (!out.contains("stale")) sleep(5000);
            }
        }
    }

    private static String read(InputStream in) throws IOException {
        ByteArrayOutputStream b = new ByteArrayOutputStream();
        byte[] buf = new byte[4096];
        int n;
        while ((n = in.read(buf)) > 0 && b.size() < 65536) b.write(buf, 0, n);
        return new String(b.toByteArray(), StandardCharsets.UTF_8).trim();
    }

    private void post(String state, String line) {
        runOnUiThread(() -> {
            if (state != null) status.setText(state);
            if (line != null) {
                CharSequence old = log.getText();
                String next = line + "\n" + old;
                log.setText(next.length() > 4000 ? next.substring(0, 4000) : next);
            }
        });
    }

    private static void sleep(long ms) { try { Thread.sleep(ms); } catch (InterruptedException ignored) {} }

    private void paint() {
        toggle.setText(running ? "Stop weaving" : "Start weaving");
        toggle.setTextColor(running ? FG : Color.BLACK);
        GradientDrawable g = new GradientDrawable();
        g.setColor(running ? PANEL : CYAN);
        g.setCornerRadius(dp(14));
        if (running) g.setStroke(dp(1), CYAN);
        toggle.setBackground(g);
        node.setEnabled(!running);
        lock.setEnabled(!running);
    }

    private TextView text(LinearLayout page, String s, int size, int color) {
        TextView t = new TextView(this);
        t.setText(s); t.setTextSize(size); t.setTextColor(color); t.setLineSpacing(dp(2), 1);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        lp.topMargin = dp(10);
        page.addView(t, lp);
        return t;
    }

    private void label(LinearLayout page, String s) {
        TextView t = text(page, s, 12, CYAN);
        t.setLetterSpacing(.11f);
        t.setTypeface(Typeface.DEFAULT_BOLD);
    }

    private EditText field(LinearLayout page, String value, String hint, int type) {
        EditText e = new EditText(this);
        e.setSingleLine(true); e.setText(value); e.setHint(hint); e.setTextColor(FG); e.setHintTextColor(0xff5d717d);
        e.setInputType(InputType.TYPE_CLASS_TEXT | type);
        e.setGravity(Gravity.CENTER_VERTICAL);
        e.setPadding(dp(12), dp(10), dp(12), dp(10));
        GradientDrawable g = new GradientDrawable();
        g.setColor(PANEL); g.setCornerRadius(dp(10)); g.setStroke(dp(1), 0xff294351);
        e.setBackground(g);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
        lp.topMargin = dp(6);
        page.addView(e, lp);
        return e;
    }

    private int dp(int v) { return Math.round(v * getResources().getDisplayMetrics().density); }
}
