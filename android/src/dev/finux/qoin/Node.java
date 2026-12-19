package dev.finux.qoin;

import java.io.*;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.nio.charset.StandardCharsets;

/** Read-only client for a FrostQore node's public port (QDEV length-prefixed frames). */
public final class Node {
    private static final int LIMIT = 65536;
    private Node() {}

    public static String call(String target, String command) throws IOException {
        String host = "127.0.0.1";
        String port = target.trim();
        int colon = port.lastIndexOf(':');
        if (colon >= 0) {
            host = port.substring(0, colon);
            port = port.substring(colon + 1);
            if (host.startsWith("[") && host.endsWith("]")) host = host.substring(1, host.length() - 1);
        }
        int p;
        try { p = Integer.parseInt(port); } catch (NumberFormatException e) { throw new IOException("Enter HOST:PORT"); }
        if (host.isEmpty() || p < 1 || p > 65535) throw new IOException("Enter HOST:PORT");
        byte[] body = command.getBytes(StandardCharsets.US_ASCII);
        try (Socket s = new Socket()) {
            s.connect(new InetSocketAddress(host, p), 5000);
            s.setSoTimeout(20000);
            DataOutputStream out = new DataOutputStream(s.getOutputStream());
            out.write(new byte[]{'Q', 'D', 'E', 'V'});
            out.writeInt(body.length);
            out.write(body);
            out.flush();
            DataInputStream in = new DataInputStream(s.getInputStream());
            byte[] magic = new byte[4];
            in.readFully(magic);
            int n = in.readInt();
            if (magic[0] != 'Q' || magic[1] != 'D' || magic[2] != 'E' || magic[3] != 'V' || n <= 0 || n > LIMIT)
                throw new IOException("Not a FrostQore node");
            byte[] reply = new byte[n];
            in.readFully(reply);
            String text = new String(reply, StandardCharsets.UTF_8);
            if (text.startsWith("ERR ")) throw new IOException(text.substring(4));
            return text;
        }
    }

    /** Returns {available, immature} for a 64-hex public lock. */
    public static String[] balance(String target, String lock) throws IOException {
        if (!lock.matches("[0-9a-f]{64}")) throw new IOException("Bad public lock");
        String[] network = call(target, "status").split(" ");
        if (network.length != 7) throw new IOException("Not a FrostQore node");
        String reply = call(target, "balance " + lock);
        String available = null, immature = null;
        for (String part : reply.split(" ")) {
            if (part.startsWith("available=")) available = part.substring(10);
            if (part.startsWith("immature=")) immature = part.substring(9);
        }
        if (available == null || immature == null) throw new IOException("Unexpected node reply");
        return new String[]{available, immature, network[0], network[2]};
    }
}
