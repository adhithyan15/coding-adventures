package env;
public final class BasicRuntime {
    private static final java.io.PushbackInputStream in =
        new java.io.PushbackInputStream(System.in, 1);
    public static void println(long x) { System.out.println(x); }
    public static long inputMore() {
        try {
            int c = in.read();
            if (c == -1) return 0L;
            in.unread(c);
            return 1L;
        } catch (java.io.IOException e) {
            throw new IllegalStateException("stdin peek failed", e);
        }
    }
    public static long readLong() {
        String s = readLine().trim();
        if (s.isEmpty()) return 0L;
        try { return Long.parseLong(s); }
        catch (NumberFormatException e) { return 0L; }
    }
    public static String readLine() {
        try {
            StringBuilder sb = new StringBuilder();
            int c;
            while ((c = in.read()) != -1 && c != '\n') sb.append((char)c);
            return sb.toString();
        } catch (java.io.IOException e) {
            throw new IllegalStateException("stdin read failed", e);
        }
    }
}
