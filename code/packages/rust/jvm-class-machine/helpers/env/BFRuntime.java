package env;
public final class BFRuntime {
    public static byte[] __tape = new byte[30000];
    public static void putchar(int c) { System.out.write(c & 0xFF); System.out.flush(); }
    public static int getchar() {
        try { int b = System.in.read(); return b < 0 ? 0 : b; }
        catch (java.io.IOException e) { return 0; }
    }
}
