package codingadventures.unixhistory

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = ModelTest()
    val replay = FixtureReplayTest()
    suite.test("replays-all-canonical-file-read-cases-through-the-package-API", replay::`replays all canonical file read cases through the package API`)
    suite.test("file-contents-are-protected-from-constructor-and-getter-mutation", t::`file contents are protected from constructor and getter mutation`)
    suite.test("resolves-paths-and-rejects-traversal-through-a-regular-file", t::`resolves paths and rejects traversal through a regular file`)
    suite.test("allocates-the-lowest-descriptor-with-independent-offsets", t::`allocates the lowest descriptor with independent offsets`)
    suite.test("kernel-methods-preserve-failure-state-and-expose-syscall-shaped-events", t::`kernel methods preserve failure state and expose syscall-shaped events`)
    exitProcess(L0Runner.runMain(suite, args))
}

class ModelTest {
    fun `file contents are protected from constructor and getter mutation`() {
        val source = byteArrayOf('A'.code.toByte(), 'B'.code.toByte())
        val file = FileNode(source)
        source[0] = 'X'.code.toByte()

        val tree = FileSystem(mapOf(1 to DirectoryNode(mapOf("file" to 2)), 2 to file))
        val exposed = (tree.resolve("/file").second as FileNode).bytes
        exposed[1] = 'Y'.code.toByte()
        val firstRead = tree.read(2, 0, 2)
        firstRead[0] = 'Z'.code.toByte()

        assertEquals("AB", tree.read(2, 0, 2).toString(Charsets.UTF_8))
        assertEquals("AB", file.bytes.toString(Charsets.UTF_8))
    }

    fun `resolves paths and rejects traversal through a regular file`() {
        val files = FileSystem.demo()
        assertEquals(1, files.resolve("//etc/../").first)
        assertEquals(listOf("notes"), files.names(4))
        val error = runCatching { files.resolve("/hello/child") }.exceptionOrNull()
        assertTrue(error is FsError)
        assertEquals("ENOTDIR", (error as FsError).code)
    }

    fun `allocates the lowest descriptor with independent offsets`() {
        val table = DescriptorTable(2)
        val first = table.open(2)
        val second = table.open(2)
        assertEquals(0, first)
        assertEquals(1, second)
        assertNull(table.open(3))
        assertTrue(table.advance(first!!, 3))
        assertEquals(3, table.get(first)?.offset)
        assertEquals(0, table.get(second!!)?.offset)
        assertTrue(table.close(first))
        assertEquals(first, table.open(3))
        assertTrue(table.close(first))
        assertFalse(table.close(first))
    }

    fun `kernel methods preserve failure state and expose syscall-shaped events`() {
        val kernel = Kernel(FileSystem.demo(), DescriptorTable(1))
        val opened = kernel.open("/hello")
        assertEquals(0, opened["fd"])
        assertEquals("EMFILE", kernel.open("/hello")["error"])
        val (read, bytes) = kernel.read(0, 5)
        assertEquals(5, read["bytes"])
        assertEquals("Hello", bytes!!.toString(Charsets.UTF_8))
        assertEquals(5, kernel.descriptors.get(0)?.offset)
        assertEquals("EBADF", kernel.read(9, 1).first["error"])
        assertEquals("EBADF", kernel.close(9)["error"])
        assertNull(kernel.close(0)["error"])
        assertEquals("EBADF", kernel.close(0)["error"])
        assertEquals("EISDIR", kernel.open("/")["error"])
        assertEquals("ENOTDIR", kernel.list("/hello")["error"])
    }
}
