package dev.finux.qoin.weaver;

import android.app.*;
import android.content.*;
import android.os.*;
import android.view.*;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.*;
import java.util.*;

/** Emulator check: accept an address from Qoin.me, then listen and mine against a real node. */
public final class WeaverSmoke extends Instrumentation {
    @Override public void onCreate(Bundle b) { super.onCreate(b); start(); }

    private static void views(View v, List<View> all) {
        all.add(v);
        if (v instanceof ViewGroup) for (int i = 0; i < ((ViewGroup) v).getChildCount(); i++) views(((ViewGroup) v).getChildAt(i), all);
    }
    private List<View> all(Activity a) { List<View> v = new ArrayList<>(); views(a.getWindow().getDecorView(), v); return v; }
    private String screen(Activity a) {
        StringBuilder s = new StringBuilder();
        runOnMainSync(() -> { for (View v : all(a)) if (v instanceof TextView) s.append(((TextView) v).getText()).append('\n'); });
        return s.toString();
    }
    private void tap(Activity a, String label) {
        boolean[] ok = {false};
        runOnMainSync(() -> { for (View v : all(a)) if (!ok[0] && v instanceof Button && label.contentEquals(((Button) v).getText())) ok[0] = v.performClick(); });
        if (!ok[0]) throw new AssertionError("no button " + label);
    }
    private void await(Activity a, String pattern, int seconds) throws Exception {
        for (int i = 0; i < seconds * 2; i++) {
            if (java.util.regex.Pattern.compile(pattern).matcher(screen(a)).find()) return;
            Thread.sleep(500);
        }
        throw new AssertionError("waited for " + pattern + " on:\n" + screen(a));
    }

    @Override public void onStart() {
        Bundle report = new Bundle();
        try {
            Context c = getTargetContext();
            String lock = "22".repeat(32), token = "ab".repeat(16);
            c.getSharedPreferences("weaver", 0).edit().clear().putString("connect", token).putString("node", "10.0.2.2:47101").commit();
            Intent reply = new Intent("dev.finux.qoin.CONNECT").setClass(c, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            Activity a = startActivitySync(new Intent(reply).putExtra("token", "cd".repeat(16)).putExtra("lock", "33".repeat(32)));
            waitForIdleSync();
            Thread.sleep(1500);
            if (press("Connect")) throw new AssertionError("accepted a reply nobody asked for");
            c.startActivity(new Intent(reply).putExtra("token", token).putExtra("lock", lock));
            boolean pressed = false;
            for (int i = 0; i < 20 && !pressed; i++) { Thread.sleep(500); pressed = press("Connect"); }
            if (!pressed) throw new AssertionError("no confirmation");
            await(a, "Qoin.me connected", 10);
            if (!screen(a).contains(lock)) throw new AssertionError("address not filled in");
            tap(a, "Listen and mine");
            await(a, "Mining\\. Proofs counted: [1-9]", 90);
            report.putString("result", "WEAVER_MINING");
            sendStatus(1, report);
            Thread.sleep(6000); // the script takes a screenshot here
            tap(a, "Pause");
            await(a, "Mining stops with the sound", 5);
            Thread.sleep(1500);
            java.lang.Process ps = Runtime.getRuntime().exec(new String[]{"ps", "-A", "-o", "ARGS"});
            String list = new String(ps.getInputStream().readAllBytes());
            if (list.contains("--weave") || list.contains("--listen")) throw new AssertionError("still running after pause:\n" + list);
            report.putString("result", "WEAVER_PASS");
            finish(Activity.RESULT_OK, report);
        } catch (Throwable t) {
            report.putString("failure", t.toString());
            finish(Activity.RESULT_CANCELED, report);
        }
    }

    private boolean press(String label) {
        AccessibilityNodeInfo root = getUiAutomation().getRootInActiveWindow();
        if (root == null) return false;
        for (AccessibilityNodeInfo n : root.findAccessibilityNodeInfosByText(label))
            if (n.isClickable() && label.equalsIgnoreCase(String.valueOf(n.getText()))) return n.performAction(AccessibilityNodeInfo.ACTION_CLICK);
        return false;
    }
}
