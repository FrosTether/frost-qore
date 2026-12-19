package dev.finux.qoin.weaver;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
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
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * QoinWeaver: mines partial-work shares for a FrostQore node on a shared-reward
 * network. It runs the frostweaver share miner (bundled as a native binary)
 * while the app is open, and pays shares to the public lock the user enters.
 * No key, password or login is needed: the payout is the public lock only, as
 * a bare 64-hex lock or the "QME1:M:1337:<lock>" identifier Qoin.me copies.
 */
public final class MainActivity extends Activity {
    private static final int FG = 0xfff2f7fb, DIM = 0xffafc3cf, CYAN = 0xff00e5ff, ORANGE = 0xffff6d00, PANEL = 0xff080b10;
    private EditText node, lock;
    private TextView status, log;
    private Button toggle, paste;
    private volatile boolean running;
    private volatile Process current;
    private Thread worker;
    private int found;
    private static final Pattern LOCK = Pattern.compile("^(?:qme1:[a-z]+:[0-9]+:)?([0-9a-f]{64})$");

    /** The 64-hex public lock in a pasted payout, or null. Accepts Qoin.me's copied identifier. */
    static String payoutLock(String raw) {
        Matcher m = LOCK.matcher(raw.replaceAll("\\s+", "").toLowerCase());
        return m.matches() ? m.group(1) : null;
    }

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
        label(page, "PAYOUT   /   YOUR QOIN.ME PUBLIC IDENTIFIER");
        lock = field(page, prefs.getString("lock", ""), "QME1:M:1337:… or 64-hex lock", InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        lock.setTypeface(Typeface.MONOSPACE);
        text(page, "In Qoin.me tap Copy public identifier, then Paste below. This is public: QoinWeaver never needs your passphrase, backup or any private key.", 13, DIM);
        paste = new Button(this);
        paste.setAllCaps(false);
        paste.setText("Paste from Qoin.me");
        paste.setOnClickListener(v -> pasteLock());
        page.addView(paste);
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
        final String payout = payoutLock(lock.getText().toString());
        if (payout == null) { status.setText("Paste the public identifier from Qoin.me (Copy public identifier). No passphrase or private key is needed."); return; }
        lock.setText(payout);
        if (target.isEmpty()) { status.setText("Enter the node as HOST:PORT."); return; }
        getSharedPreferences("weaver", MODE_PRIVATE).edit().putString("node", target).putString("lock", payout).apply();
        final File bin = new File(getApplicationInfo().nativeLibraryDir, "libfrostweaver.so");
        running = true;
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        paint();
        status.setText("Connecting to " + target + "…");
        worker = new Thread(() -> loop(bin, target, payout), "QoinWeaver");
        worker.start();
    }

    private void stop() {
        running = false;
        Process p = current;
        if (p != null) p.destroy();
        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        runOnUiThread(this::paint);
    }

    private void loop(File bin, String target, String payout) {
        try {
            String[] s = Node.call(target, "status").split(" ");
            post("Node " + (s.length > 2 ? s[0] + " · height " + s[2] : "connected"), null);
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
                Process p = new ProcessBuilder(bin.getAbsolutePath(), target, payout, "--share").redirectErrorStream(true).start();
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

    private void pasteLock() {
        ClipboardManager cm = getSystemService(ClipboardManager.class);
        ClipData clip = cm == null ? null : cm.getPrimaryClip();
        CharSequence t = clip != null && clip.getItemCount() > 0 ? clip.getItemAt(0).coerceToText(this) : null;
        String found = t == null ? null : payoutLock(t.toString());
        if (found == null) { status.setText("The clipboard has no Qoin.me identifier. In Qoin.me tap Copy public identifier first."); return; }
        lock.setText(found);
        status.setText("Payout set from Qoin.me.");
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
        paste.setEnabled(!running);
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
