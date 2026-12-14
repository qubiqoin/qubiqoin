package org.qubiqoin.mobile

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.nio.file.Files
import java.nio.file.LinkOption.NOFOLLOW_LINKS
import java.nio.file.StandardCopyOption.ATOMIC_MOVE
import java.nio.file.StandardCopyOption.REPLACE_EXISTING
import java.security.SecureRandom
import java.text.Normalizer

private const val LEGACY = "legacy"
private val opaqueId = Regex("[0-9a-f]{32}")
private val backupMarker = Regex("backup-[0-9a-f]{64}")

/** A display name never selects a wallet directory or a Keystore key. */
@ConsistentCopyVisibility
data class WalletProfile internal constructor(
    val id: String,
    val name: String,
    val missing: Boolean = false
) {
    init {
        require(id == LEGACY || opaqueId.matches(id)) { "Invalid wallet identifier." }
    }

    internal val settingsName get() = if (id == LEGACY) "mobile" else "mobile.$id"
    internal val deviceName get() = if (id == LEGACY) "device" else "device.$id"
    internal val keyAlias get() = if (id == LEGACY) "qbq.mobile.unlock.v1" else "qbq.mobile.unlock.v1.$id"

    internal companion object {
        val original = WalletProfile(LEGACY, "Main wallet")
    }
}

/**
 * Only identifiers, local labels and the selected identifier go in the index.
 * The legacy wallet, its backup marker and previously enrolled key stay put.
 * Use the supplied context's no-backup directory, including for isolated
 * ContextWrappers. Native calls receive the captured profile explicitly.
 */
class WalletProfiles private constructor(private val root: File, private val context: Context?) {
    constructor(context: Context) : this(context.noBackupFilesDir, context)
    internal constructor(root: File) : this(root, null)

    private val index = root.resolve("wallet-profiles-v1.json")
    private val folders = root.resolve("wallets")
    private data class Registry(val active: String?, val wallets: List<WalletProfile>)

    private companion object {
        val gate = Any()
        val random = SecureRandom()
        const val HEX = "0123456789abcdef"
        const val UNAVAILABLE = "Wallet storage is unavailable. Check the app's private storage."
        const val MISSING = "This wallet file is missing. Select another wallet or restore into a new one."

        fun label(input: String): String {
            val name = Normalizer.normalize(input.trim(), Normalizer.Form.NFC)
            require(name.isNotBlank() && name != "." && name != ".." && name.codePointCount(0, name.length) <= 40 &&
                input.codePoints().noneMatch { c ->
                    c == '/'.code || c == '\\'.code || Character.isISOControl(c) ||
                        Character.getType(c) in setOf(Character.FORMAT.toInt(), Character.LINE_SEPARATOR.toInt(),
                            Character.PARAGRAPH_SEPARATOR.toInt(), Character.SURROGATE.toInt())
                }) { "Use a wallet name of 1–40 characters without control characters or slashes." }
            return name
        }

        fun unique(name: String, wallets: List<WalletProfile>, except: String? = null) {
            require(wallets.none { it.id != except && it.name.equals(name, ignoreCase = true) }) {
                "Another wallet already uses this name."
            }
        }

        fun regular(file: File): Boolean {
            if (Files.notExists(file.toPath(), NOFOLLOW_LINKS)) return false
            check(Files.isRegularFile(file.toPath(), NOFOLLOW_LINKS)) { UNAVAILABLE }
            return true
        }

        fun directory(folder: File, create: Boolean = false): Boolean {
            val path = folder.toPath()
            if (Files.notExists(path, NOFOLLOW_LINKS)) {
                if (!create) return false
                Files.createDirectory(path)
            }
            check(Files.isDirectory(path, NOFOLLOW_LINKS)) { UNAVAILABLE }
            return true
        }
    }

    fun preferences(profile: WalletProfile): SharedPreferences =
        checkNotNull(context).getSharedPreferences(profile.settingsName, Context.MODE_PRIVATE)

    fun list(): List<WalletProfile> = synchronized(gate) { load().wallets.toList() }

    fun current(): WalletProfile? = synchronized(gate) {
        val state = load()
        state.wallets.firstOrNull { it.id == state.active }
    }

    fun first(): WalletProfile = synchronized(gate) {
        check(load().wallets.isEmpty()) { "Select an existing wallet or add a new wallet." }
        WalletProfile.original
    }

    /** Unfinished drafts have no index entry and no wallet directory. */
    fun draft(name: String): WalletProfile = synchronized(gate) {
        val saved = load().wallets
        val clean = label(name)
        unique(clean, saved)
        var id: String
        do {
            val bytes = ByteArray(16).also(random::nextBytes)
            id = buildString(32) {
                for (b in bytes) {
                    append(HEX[(b.toInt() ushr 4) and 15])
                    append(HEX[b.toInt() and 15])
                }
            }
        } while (saved.any { it.id == id } || !Files.notExists(folders.resolve(id).toPath(), NOFOLLOW_LINKS))
        WalletProfile(id, clean)
    }

    /** Call after create/restore has written the encrypted file, or when switching. */
    fun select(profile: WalletProfile) = synchronized(gate) {
        check(present(profile)) { MISSING }
        load(profile)
        Unit
    }

    fun rename(profile: WalletProfile, name: String): WalletProfile = synchronized(gate) {
        val state = load()
        val old = checkNotNull(state.wallets.find { it.id == profile.id }) { MISSING }
        val clean = label(name)
        unique(clean, state.wallets, old.id)
        val updated = old.copy(name = clean)
        save(state.copy(wallets = state.wallets.map { if (it.id == old.id) updated else it }))
        updated
    }

    private fun home(profile: WalletProfile, create: Boolean = false): File {
        check(directory(root)) { UNAVAILABLE }
        if (profile.id == LEGACY) return root
        val folder = folders.resolve(profile.id)
        if (directory(folders, create)) directory(folder, create)
        return folder
    }

    internal fun present(profile: WalletProfile): Boolean =
        regular(home(profile).resolve("mobile.wallet"))

    /** A null status path represents a known but missing wallet, never an empty draft. */
    internal fun nativeHome(profile: WalletProfile, operation: String): File? = synchronized(gate) {
        val existing = present(profile)
        val creating = operation == "create" || operation == "restore"
        if (!existing || creating) {
            val state = load()
            val known = state.wallets.any { it.id == profile.id }
            if (!existing && (known || profile.missing)) {
                if (operation == "status" || operation == "lock") return@synchronized null
                error(MISSING)
            }
            if (creating) {
                check(!existing && !known && (profile.id != LEGACY || state.wallets.isEmpty())) {
                    "Choose a new wallet before creating or restoring."
                }
                unique(label(profile.name), state.wallets)
            } else if (operation !in setOf("status", "switch", "lock")) {
                error(MISSING)
            }
        }
        home(profile, create = creating)
    }

    // Recover a completed native write if the process stopped between creation
    // and selection. A directory alone is never proof of a completed wallet.
    private fun load(selecting: WalletProfile? = null): Registry {
        val original = read()
        val entries = original.wallets.associateByTo(linkedMapOf()) { it.id }
        fun discover(profile: WalletProfile) {
            if (entries.containsKey(profile.id)) return
            val folder = home(profile)
            if (!present(profile) && checkNotNull(folder.list()) { UNAVAILABLE }.none(backupMarker::matches)) return
            var name = if (selecting?.id == profile.id) {
                label(selecting.name).also { unique(it, original.wallets, profile.id) }
            } else profile.name
            var suffix = 1
            while (entries.values.any { it.name.equals(name, ignoreCase = true) }) {
                name = "${profile.name} ${++suffix}"
            }
            entries[profile.id] = profile.copy(name = name)
        }
        discover(WalletProfile.original)
        if (directory(folders)) {
            val ids = checkNotNull(folders.list()) { UNAVAILABLE }
            ids.filter(opaqueId::matches).sorted().forEach { id ->
                discover(WalletProfile(id, "Wallet ${id.take(8)}"))
            }
        }
        val wallets = entries.values.map { it.copy(missing = !present(it)) }
        if (selecting != null) check(wallets.any { it.id == selecting.id && !it.missing }) { MISSING }
        val state = Registry(selecting?.id ?: original.active ?: wallets.firstOrNull()?.id, wallets)
        if (entries.size != original.wallets.size || original.active != state.active) save(state)
        return state
    }

    private fun read(): Registry {
        if (!regular(index)) return Registry(null, emptyList())
        try {
            val data = JSONObject(index.readText(Charsets.UTF_8))
            check(data.get("version") == 1)
            val items = data.getJSONArray("wallets")
            val wallets = List(items.length()) { i ->
                val item = items.getJSONObject(i)
                WalletProfile(item.get("id") as String, label(item.get("name") as String))
            }
            val selected = data.get("active") as String
            check(wallets.map { it.id }.toSet().size == wallets.size)
            check(wallets.map { it.name }.toSortedSet(String.CASE_INSENSITIVE_ORDER).size == wallets.size)
            check(wallets.any { it.id == selected })
            return Registry(selected, wallets)
        } catch (_: Exception) {
            error("The saved wallet list is unreadable. Keep your app data and recovery backups.")
        }
    }

    private fun save(state: Registry) {
        val rows = JSONArray()
        for (p in state.wallets) rows.put(JSONObject().put("id", p.id).put("name", p.name))
        val data = JSONObject().put("version", 1).put("active", checkNotNull(state.active)).put("wallets", rows)
        val tmp = Files.createTempFile(root.toPath(), ".profiles-", ".tmp")
        FileOutputStream(tmp.toFile()).use {
            it.write(data.toString().toByteArray(Charsets.UTF_8))
            it.fd.sync()
        }
        Files.move(tmp, index.toPath(), ATOMIC_MOVE, REPLACE_EXISTING)
    }
}
