package org.qubiqoin.mobile

import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

/** Private test directories stand in for distinct noBackupFilesDir roots.
 * The fixture files contain only test tags. No native library or real keys. */
class WalletProfilesTest {
    @get:Rule val temp = TemporaryFolder()

    private fun complete(store: WalletProfiles, p: WalletProfile, op: String = "create"): File {
        val home = checkNotNull(store.nativeHome(p, op))
        val file = home.resolve("mobile.wallet")
        assertTrue(file.createNewFile())
        file.writeText("fixture-${p.id}")
        store.select(p)
        return home
    }

    @Test fun legacyRemainsInPlaceWithItsOriginalConfiguration() {
        val root = temp.newFolder()
        val file = root.resolve("mobile.wallet").apply { writeText("original") }
        val marker = root.resolve("backup-" + "a".repeat(64)).apply { writeText("confirmed") }
        val store = WalletProfiles(root)
        val first = checkNotNull(store.current())
        assertEquals("legacy", first.id)
        assertEquals("Main wallet", first.name)
        assertEquals("mobile", first.settingsName)
        assertEquals("device", first.deviceName)
        assertEquals("qbq.mobile.unlock.v1", first.keyAlias)
        assertEquals(root, store.nativeHome(first, "unlock"))
        assertThrows(IllegalStateException::class.java) { store.nativeHome(first, "restore") }
        assertThrows(IllegalStateException::class.java) { store.first() }
        assertEquals("original", file.readText())
        assertEquals("confirmed", marker.readText())
        assertFalse(root.resolve("wallets").exists())
    }

    @Test fun newAndRestoredWalletsKeepSeparateKeysPreferencesAndSelection() {
        val root = temp.newFolder()
        val store = WalletProfiles(root)
        assertNull(store.current())
        val main = store.first()
        assertEquals(root, complete(store, main))
        val second = store.draft("  Savings  ")
        assertTrue(second.id.matches(Regex("[a-f0-9]{32}")))
        assertEquals("Savings", second.name)
        val restored = store.draft("Travel")
        assertNotEquals(second.id, restored.id)
        val savings = complete(store, second)
        val travel = complete(store, restored, "restore")
        assertEquals(root.resolve("wallets/${second.id}"), savings)
        assertEquals(root.resolve("wallets/${restored.id}"), travel)
        assertEquals(3, store.list().map { it.deviceName }.distinct().size)
        assertEquals(3, store.list().map { it.settingsName }.distinct().size)
        assertEquals(3, store.list().map { it.keyAlias }.distinct().size)
        assertEquals(restored, WalletProfiles(root).current())
        val renamed = store.rename(second, "Reserve")
        assertEquals(second.keyAlias, renamed.keyAlias)
        assertEquals(second.deviceName, renamed.deviceName)
        assertEquals(second.settingsName, renamed.settingsName)
        assertEquals(savings, store.nativeHome(renamed, "switch"))
        assertEquals(restored, WalletProfiles(root).current())
        store.select(second) // A stale callback must not undo the rename.
        assertEquals(renamed, WalletProfiles(root).current())
        store.select(main)
        assertEquals(main, WalletProfiles(root).current())
        assertEquals(listOf(main, renamed, restored), store.list())
    }

    @Test fun draftsAndFailedCreationsDoNotAppearInTheList() {
        val root = temp.newFolder()
        val store = WalletProfiles(root)
        val main = store.first()
        assertTrue(root.listFiles()!!.isEmpty())
        complete(store, main)
        val draft = store.draft("Cancelled")
        val folder = checkNotNull(store.nativeHome(draft, "switch"))
        assertFalse(folder.exists())
        assertEquals(folder, store.nativeHome(draft, "status"))
        assertFalse(folder.exists())
        assertThrows(IllegalStateException::class.java) { store.select(draft) }
        assertThrows(IllegalStateException::class.java) { store.nativeHome(draft, "unlock") }
        // A native validation error may leave a folder with no wallet file.
        assertEquals(folder, store.nativeHome(draft, "restore"))
        assertTrue(folder.isDirectory)
        assertEquals(listOf(main), WalletProfiles(root).list())
        assertEquals(main, WalletProfiles(root).current())
        assertNotEquals(draft.id, store.draft("Cancelled").id)
        // Conversely a successful native write must survive process death
        // before the UI has had a chance to commit the selected wallet.
        folder.resolve("mobile.wallet").writeText("fixture")
        val reopened = WalletProfiles(root)
        assertTrue(reopened.list().any { it.id == draft.id && !it.missing })
        assertEquals(main, reopened.current())
    }

    @Test fun aMissingSavedWalletCannotBeRecreatedOrReplacedWithTheLegacyWallet() {
        val source = temp.newFolder()
        val store = WalletProfiles(source)
        complete(store, store.first())
        val saved = store.draft("Everyday")
        complete(store, saved)
        val root = temp.newFolder()
        val index = "wallet-profiles-v1.json"
        source.resolve(index).copyTo(root.resolve(index))
        root.resolve("mobile.wallet").writeText("other")
        val reopened = WalletProfiles(root)
        val missing = checkNotNull(reopened.current())
        assertEquals(saved.id, missing.id)
        assertTrue(missing.missing)
        assertFalse(reopened.present(saved))
        assertNull(reopened.nativeHome(saved, "status"))
        assertNull(reopened.nativeHome(missing, "lock"))
        for (op in listOf("switch", "create", "restore", "unlock", "review", "send")) {
            assertThrows(IllegalStateException::class.java) { reopened.nativeHome(saved, op) }
        }
        assertThrows(IllegalStateException::class.java) { reopened.select(saved) }
        assertFalse(root.resolve("wallets").exists())
        assertEquals("other", root.resolve("mobile.wallet").readText())
        val old = temp.newFolder()
        old.resolve("backup-" + "1".repeat(64)).writeText("confirmed")
        val legacy = WalletProfiles(old)
        assertTrue(checkNotNull(legacy.current()).missing)
        assertThrows(IllegalStateException::class.java) { legacy.first() }
        assertThrows(IllegalStateException::class.java) { legacy.nativeHome(WalletProfile.original, "create") }
    }

    @Test fun namesAreLabelsAndIdsAreStrict() {
        val root = temp.newFolder()
        val store = WalletProfiles(root)
        val main = store.first()
        complete(store, main)
        for (bad in listOf("", "  ", ".", "..", "x/y", "x\\y", "a\nb", "x\u202ey", "a".repeat(41), "MAIN WALLET")) {
            assertThrows(IllegalArgumentException::class.java) { store.draft(bad) }
        }
        val named = store.draft("Cafe\u0301")
        assertEquals("Café", named.name)
        complete(store, named)
        assertThrows(IllegalArgumentException::class.java) { store.rename(main, "café") }
        for (bad in listOf("", "../legacy", "LEGACY", "ABCDEF".repeat(5)+"AA", "a".repeat(33), "a".repeat(31), "/tmp")) {
            assertThrows(IllegalArgumentException::class.java) { WalletProfile(bad, "Test") }
        }
        assertEquals(named, store.current())
    }

    @Test fun rootsRemainIsolatedAndCorruptMetadataCannotSelectAnotherWallet() {
        val root = temp.newFolder()
        val other = temp.newFolder()
        val store = WalletProfiles(root)
        val receiver = WalletProfiles(other)
        complete(store, store.first())
        val second = store.draft("Second")
        complete(store, second)
        assertEquals(emptyList<WalletProfile>(), receiver.list())
        assertEquals(other, complete(receiver, receiver.first()))
        assertEquals(second, store.current())
        assertEquals(WalletProfile.original, receiver.current())
        val broken = temp.newFolder()
        broken.resolve("mobile.wallet").writeText("untouched")
        broken.resolve("wallet-profiles-v1.json").writeText(
            """{"version":1,"active":"../","wallets":[{"id":"../","name":"Broken"}]}"""
        )
        assertThrows(IllegalStateException::class.java) { WalletProfiles(broken).current() }
        assertEquals("untouched", broken.resolve("mobile.wallet").readText())
    }
}
