package dev.finux.qoin.weaver;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.*;
import android.graphics.*;
import android.graphics.drawable.GradientDrawable;
import android.media.*;
import android.os.*;
import android.text.InputType;
import android.view.*;
import android.widget.*;
import dev.finux.qoin.Node;
import java.io.*;
import java.lang.Process;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;

/**
 * FrostWeaver: connect a Qoin.me address, listen to the chain, and mine while
 * the sound plays. Both the sound and the mining come from the bundled native
 * frostweaver program, which rebuilds each block's sine on this phone.
 * This app never sees a spend key; it only holds a public address.
 */
public final class MainActivity extends Activity {
    private static final int FG = 0xfff2f7fb, DIM = 0xffafc3cf, CYAN = 0xff00e5ff, ORANGE = 0xffff6d00, PANEL = 0xff080b10;
    private static final String[] TONES = {"174", "285", "396", "417", "528", "639", "741", "852", "963"};
    private static final String WALLET = "dev.finux.qoin.genesis", CONNECT = "dev.finux.qoin.CONNECT";
    private SharedPreferences prefs;
    private EditText node, address;
    private Spinner tone;
    private TextView status, earned, log;
    private Button toggle;
    private Scope scope;
    private AudioManager audio;
    private AudioFocusRequest focus;
    private String token;
    private volatile Session session;

    @Override public void onCreate(Bundle b) {
        super.onCreate(b);
        getWindow().setStatusBarColor(Color.BLACK);
        getWindow().setNavigationBarColor(Color.BLACK);
        audio = getSystemService(AudioManager.class);
        setVolumeControlStream(AudioManager.STREAM_MUSIC);
        prefs = getSharedPreferences("weaver", MODE_PRIVATE);
        token = prefs.getString("connect", null);
        LinearLayout page = new LinearLayout(this);
        page.setOrientation(LinearLayout.VERTICAL);
        page.setPadding(dp(22), dp(20), dp(22), dp(28));
        page.setBackgroundColor(Color.BLACK);
        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(Color.BLACK);
        scroll.setOnApplyWindowInsetsListener((v, w) -> {
            android.graphics.Insets i = w.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            v.setPadding(i.left, i.top, i.right, i.bottom);
            return w;
        });
        scroll.addView(page);
        setContentView(scroll);

        text(page, "FrostWeaver", 30, CYAN).setTypeface(Typeface.DEFAULT_BOLD);
        text(page, "Listen to the chain and mine while it plays. Test coins only: they have no value.", 15, DIM);
        scope = new Scope();
        LinearLayout.LayoutParams wave = new LinearLayout.LayoutParams(-1, dp(120));
        wave.topMargin = dp(12);
        page.addView(scope, wave);
        toggle = button(page, "", () -> { if (session != null) stop("Paused. Mining stops with the sound."); else start(); });
        status = text(page, "", 15, ORANGE);
        earned = text(page, "", 16, FG);

        label(page, "PAY MY REWARDS TO");
        address = field(page, prefs.getString("lock", ""), "you.qoin.me, or a 64-character address");
        button(page, "Connect Qoin.me", this::connect);
        label(page, "ICELINKER NODE");
        node = field(page, prefs.getString("node", ""), "node.example.com:47101");
        label(page, "SOLFEGGIO RECORDED ON MY PROOFS");
        tone = new Spinner(this);
        String[] names = new String[TONES.length];
        for (int i = 0; i < names.length; i++) names[i] = TONES[i] + " Hz";
        ArrayAdapter<String> items = new ArrayAdapter<>(this, android.R.layout.simple_spinner_item, names);
        items.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
        tone.setAdapter(items);
        tone.setSelection(Math.max(0, Math.min(TONES.length - 1, prefs.getInt("tone", 4))));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, dp(52));
        lp.topMargin = dp(6);
        page.addView(tone, lp);
        text(page, "Listeners split 80% of each block by the mining work they do, over the last 12 blocks. A desktop computer finds more proofs than a phone. Mining uses battery and warms the phone, and pauses if it gets hot. Keep this screen open.", 14, DIM);
        log = text(page, "", 13, DIM);
        log.setTypeface(Typeface.MONOSPACE);
        paint();
        accept(getIntent());
    }

    @Override protected void onNewIntent(Intent i) { super.onNewIntent(i); setIntent(i); accept(i); }
    @Override protected void onStop() { super.onStop(); stop(null); }

    // ---- Qoin.me ----

    /** Ask Qoin.me for the public address. It answers only after the owner unlocks it and agrees. */
    private void connect() {
        byte[] raw = new byte[16];
        new SecureRandom().nextBytes(raw);
        StringBuilder t = new StringBuilder();
        for (byte x : raw) t.append(String.format("%02x", x & 255));
        token = t.toString();
        prefs.edit().putString("connect", token).apply();
        try {
            startActivity(new Intent(CONNECT).setClassName(WALLET, "dev.finux.qoin.MainActivity").putExtra("token", token));
        } catch (ActivityNotFoundException e) {
            status.setText("Qoin.me isn't installed, or needs updating. You can paste your public address instead.");
        }
    }

    /** Only a reply to our own latest request counts, and the owner confirms the address. */
    private void accept(Intent i) {
        if (i == null || !CONNECT.equals(i.getAction())) return;
        String lock = i.getStringExtra("lock"), reply = i.getStringExtra("token");
        i.setAction(Intent.ACTION_MAIN);
        if (token == null || !token.equals(reply) || lock == null || !lock.matches("[0-9a-f]{64}")) return;
        token = null;
        prefs.edit().remove("connect").apply();
        new AlertDialog.Builder(this).setTitle("Pay rewards here?")
            .setMessage(lock + "\n\nCheck that this matches the address in Qoin.me. Only the public address was shared, never your keys.")
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Connect", (d, w) -> {
                stop(null);
                address.setText(lock);
                prefs.edit().putString("lock", lock).apply();
                status.setText("Qoin.me connected.");
            }).show();
    }

    // ---- Listening and mining ----

    private void start() {
        String target = node.getText().toString().trim(), payout = address.getText().toString().trim().toLowerCase(java.util.Locale.ROOT);
        if (payout.startsWith("qme1:m:1337:")) payout = payout.substring(12);
        if (!payout.matches("[0-9a-f]{64}") && !payout.matches("[a-z0-9-]{1,32}\\.qoin\\.me")) { status.setText("Connect Qoin.me, or enter your qoin.me name or public address."); return; }
        if (target.isEmpty()) { status.setText("Enter an icelinker node as HOST:PORT."); return; }
        int pick = tone.getSelectedItemPosition();
        prefs.edit().putString("node", target).putString("lock", payout).putInt("tone", pick).apply();
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(media())
            .setOnAudioFocusChangeListener(c -> { if (c < 0) stop("Another app took over the sound, so mining stopped."); })
            .build();
        if (audio.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) { status.setText("Another app is using the sound. Try again."); return; }
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        session = new Session(target, payout, TONES[pick]);
        status.setText("Connecting…");
        new Thread(session::play, "FrostWeaver sound").start();
        paint();
    }

    private void stop(String why) {
        Session s = session;
        session = null;
        if (s != null) s.close();
        if (focus != null) { audio.abandonAudioFocusRequest(focus); focus = null; }
        getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        if (why != null) status.setText(why);
        scope.clear();
        paint();
    }

    private static AudioAttributes media() {
        return new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build();
    }

    /** One press of play. The miner process lives only while sound is going out. */
    private final class Session {
        final String target, hz;
        String payout;
        volatile boolean open = true;
        private Process miner, player;
        private AudioTrack track;
        private int counted;
        private long nextBalance;

        Session(String target, String payout, String hz) { this.target = target; this.payout = payout; this.hz = hz; }

        void play() {
            while (open) {
                try {
                    String[] s = Node.call(target, "status").split(" ");
                    if (s.length != 7 || !s[0].equals("OM-REHEARSAL")) { end("This node isn't on the FrostWeaver test chain."); return; }
                    if (payout.endsWith(".qoin.me")) payout = Node.call(target, "resolve " + payout).trim();
                    if (!payout.matches("[0-9a-f]{64}")) { end("The node gave an invalid address for that name."); return; }
                    long next = Long.parseLong(s[2]);
                    if (next == 0) { say("Waiting for the first block to listen to."); rest(10000); continue; }
                    track(next - 1);
                } catch (IOException | RuntimeException e) {
                    mine(false);
                    if (!open) return;
                    String m = e.getMessage();
                    if (m != null && m.contains("name not registered")) { end("That qoin.me name isn't registered on this chain. Use your public address."); return; }
                    say("Trying again: " + (m == null ? "no reply from the node" : m));
                    rest(5000);
                }
            }
        }

        /** Play block `height` once: five minutes, rebuilt here from the block. */
        private void track(long height) throws IOException {
            AudioFormat format = new AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(48000).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build();
            Process p;
            AudioTrack t;
            synchronized (this) {
                if (!open) return;
                p = player = run(String.valueOf(height), "--listen");
                t = track = new AudioTrack.Builder().setAudioAttributes(media()).setAudioFormat(format).setBufferSizeInBytes(48000 * 4).setTransferMode(AudioTrack.MODE_STREAM).build();
                t.setVolume(.3f);
                t.play();
            }
            long total = 0;
            try (DataInputStream in = new DataInputStream(new BufferedInputStream(p.getInputStream(), 1 << 16))) {
                byte[] buf = new byte[19200]; // a tenth of a second
                while (open) {
                    try { in.readFully(buf); } catch (EOFException e) { break; }
                    if (t.write(buf, 0, buf.length) != buf.length) break;
                    total += buf.length;
                    scope.show(buf);
                    if (total % (buf.length * 10L) == 0) check(height, (int) (total / 192000));
                }
            } catch (IOException e) {
                if (open) throw e;
            } finally {
                p.destroy();
                synchronized (this) {
                    if (track == t) { track = null; release(t); }
                }
            }
            if (open && total == 0) throw new IOException("the block's sound could not be rebuilt");
        }

        /** Once a second: mine only with audible sound and a cool phone. */
        private void check(long height, int second) {
            boolean silent = audio.getStreamVolume(AudioManager.STREAM_MUSIC) == 0;
            boolean hot = getSystemService(PowerManager.class).getCurrentThermalStatus() >= PowerManager.THERMAL_STATUS_SEVERE;
            mine(!silent && !hot);
            String now = "Block " + height + "  ·  " + second / 60 + ":" + String.format("%02d", second % 60) + " / 5:00\n";
            say(now + (silent ? "Turn the volume up to mine." : hot ? "Phone is hot. Mining paused; the sound keeps playing." : "Mining. Proofs counted: " + counted));
            if (SystemClock.elapsedRealtime() > nextBalance) {
                nextBalance = SystemClock.elapsedRealtime() + 60000;
                new Thread(() -> {
                    try {
                        String[] r = Node.balance(target, payout);
                        ui(() -> earned.setText(r[0] + " test FQN ready\n" + r[1] + " test FQN maturing"));
                    } catch (IOException ignored) {}
                }).start();
            }
        }

        private synchronized void mine(boolean on) {
            if (miner != null && !miner.isAlive()) miner = null;
            if (!on || !open) {
                if (miner != null) miner.destroy();
                miner = null;
            } else if (miner == null) {
                try {
                    Process p = miner = run(payout, "--weave", hz);
                    new Thread(() -> read(p), "FrostWeaver miner").start();
                } catch (IOException e) { note("miner: " + e.getMessage()); }
            }
        }

        private void read(Process p) {
            try (BufferedReader r = new BufferedReader(new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
                for (String line; (line = r.readLine()) != null; ) {
                    if (line.contains("counted for")) counted++;
                    note(line);
                }
            } catch (IOException ignored) {}
        }

        private Process run(String... args) throws IOException {
            java.util.List<String> all = new java.util.ArrayList<>();
            all.add(new File(getApplicationInfo().nativeLibraryDir, "libfrostweaver.so").getPath());
            all.add(target);
            all.addAll(java.util.Arrays.asList(args));
            ProcessBuilder b = new ProcessBuilder(all);
            // Sound is raw bytes on stdout, so its errors must stay apart.
            if (args[1].equals("--listen")) b.redirectError(new File("/dev/null")); else b.redirectErrorStream(true);
            return b.start();
        }

        synchronized void close() {
            open = false;
            if (miner != null) miner.destroy();
            if (player != null) player.destroy();
            miner = player = null;
            // Pausing unblocks a pending write; the sound thread then releases the track.
            if (track != null) try { track.pause(); track.flush(); } catch (IllegalStateException ignored) {}
        }

        private void release(AudioTrack t) { try { t.stop(); } catch (IllegalStateException ignored) {} t.release(); }
        private void rest(long ms) { for (long i = 0; i < ms && open; i += 200) SystemClock.sleep(200); }
        private void ui(Runnable r) { runOnUiThread(() -> { if (session == this) r.run(); }); }
        private void say(String s) { ui(() -> status.setText(s)); }
        private void end(String why) { ui(() -> stop(why)); }
        private void note(String line) {
            ui(() -> {
                String next = line + "\n" + log.getText();
                log.setText(next.length() > 2000 ? next.substring(0, 2000) : next);
            });
        }
    }

    /** The real samples being played: left ear, right ear, and their difference. */
    private final class Scope extends View {
        private static final int N = 240;
        private final float[][] lines = new float[3][N];
        private final Paint pen = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Path path = new Path();
        Scope() {
            super(MainActivity.this);
            setContentDescription("Waveform of the playing block: left ear, right ear and their difference");
            pen.setStyle(Paint.Style.STROKE);
            pen.setStrokeWidth(dp(2));
        }
        void show(byte[] pcm) {
            float[][] next = new float[3][N];
            for (int i = 0; i < N; i++) {
                int at = i * 4 * 4; // every 4th frame: 20 ms across the screen
                next[0][i] = ((short) (pcm[at] & 255 | pcm[at + 1] << 8)) / 32768f;
                next[1][i] = ((short) (pcm[at + 2] & 255 | pcm[at + 3] << 8)) / 32768f;
                next[2][i] = (next[0][i] - next[1][i]) / 2;
            }
            post(() -> { if (session != null) { System.arraycopy(next, 0, lines, 0, 3); invalidate(); } });
        }
        void clear() { for (int k = 0; k < 3; k++) lines[k] = new float[N]; invalidate(); }
        @Override protected void onDraw(Canvas c) {
            int[] colors = {CYAN, ORANGE, FG};
            for (int k = 0; k < 3; k++) {
                path.rewind();
                for (int i = 0; i < N; i++) {
                    float x = getWidth() * i / (N - 1f), y = getHeight() * (.5f - .45f * lines[k][i]);
                    if (i == 0) path.moveTo(x, y); else path.lineTo(x, y);
                }
                pen.setColor(colors[k]);
                pen.setAlpha(k == 2 ? 255 : 170);
                c.drawPath(path, pen);
            }
        }
    }

    // ---- Views ----

    private void paint() {
        boolean on = session != null;
        toggle.setText(on ? "Pause" : "Listen and mine");
        toggle.setTextColor(on ? FG : Color.BLACK);
        toggle.setBackground(box(on ? PANEL : CYAN, on ? CYAN : 0));
        node.setEnabled(!on);
        address.setEnabled(!on);
        tone.setEnabled(!on);
    }

    private GradientDrawable box(int fill, int stroke) {
        GradientDrawable g = new GradientDrawable();
        g.setColor(fill);
        g.setCornerRadius(dp(14));
        if (stroke != 0) g.setStroke(dp(1), stroke);
        return g;
    }

    private Button button(LinearLayout page, String s, Runnable click) {
        Button b = new Button(this);
        b.setText(s); b.setAllCaps(false); b.setTextSize(17); b.setTextColor(FG);
        b.setBackground(box(PANEL, 0xff294351));
        b.setOnClickListener(v -> click.run());
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, dp(56));
        lp.topMargin = dp(12);
        page.addView(b, lp);
        return b;
    }

    private TextView text(LinearLayout page, String s, int size, int color) {
        TextView t = new TextView(this);
        t.setText(s); t.setTextSize(size); t.setTextColor(color); t.setLineSpacing(dp(2), 1);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.topMargin = dp(10);
        page.addView(t, lp);
        return t;
    }

    private void label(LinearLayout page, String s) {
        TextView t = text(page, s, 12, CYAN);
        t.setLetterSpacing(.08f);
        t.setTypeface(Typeface.DEFAULT_BOLD);
    }

    private EditText field(LinearLayout page, String value, String hint) {
        EditText e = new EditText(this);
        e.setSingleLine(true); e.setText(value); e.setHint(hint); e.setTextColor(FG); e.setHintTextColor(0xff8a9ba6);
        e.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        e.setTextSize(15);
        e.setGravity(Gravity.CENTER_VERTICAL);
        e.setPadding(dp(12), dp(12), dp(12), dp(12));
        e.setBackground(box(PANEL, 0xff294351));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.topMargin = dp(6);
        page.addView(e, lp);
        return e;
    }

    private int dp(int v) { return Math.round(v * getResources().getDisplayMetrics().density); }
}
