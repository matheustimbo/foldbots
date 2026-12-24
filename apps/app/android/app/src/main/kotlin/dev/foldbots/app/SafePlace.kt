package dev.foldbots.app

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.system.Os
import android.system.OsConstants
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileOutputStream
import java.security.KeyStore
import java.security.MessageDigest
import java.util.concurrent.Executors
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Android: a file for each service, encrypted with a key of the Android Keystore, for `lib/platform/safe/safe_place.dart`.
 * What it sets:
 *
 * - The key is `dev.foldbots.app.credential`, or `dev.foldbots.app.trial` in a build that is not a release: AES of 256 bits,
 *   for GCM alone. The Keystore makes it and never gives it out, not to this app either. It asks for no finger and no
 *   code, for the app opens without one, and the system reads no file of an app before the phone was first unlocked.
 * - The nonce is the Keystore's, a new one for each write. The origin of the service is authenticated with the text: the file
 *   of one service, put in the place of another's, does not open.
 * - The files are in `noBackupFilesDir`, which no backup and no move to another phone takes. The manifest leaves the rest of
 *   the app out of both too. The key would not go with them anyhow.
 * - A write goes to a file beside, down to the disk, and then takes the place of the one before in one step, and the folder
 *   goes down to the disk too. It is done only then. `SharedPreferences.apply` and `AtomicFile` tell nobody of a write that
 *   failed.
 *
 * A file that is not there is no error. One that does not open is, and it stays where it is. Nothing of an error is told.
 */
class SafePlace(context: Context, messenger: BinaryMessenger) {
    private val folder = File(context.noBackupFilesDir, "safe")
    private val thread = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())
    private val channel = MethodChannel(messenger, "dev.foldbots.app/safe")

    init {
        // The Keystore may take a while, and nothing on screen waits for it.
        channel.setMethodCallHandler { call, result ->
            thread.execute {
                val answer = runCatching { answer(call) }
                main.post { answer.fold(result::success) { result.error("shut", null, null) } }
            }
        }
    }

    fun close() {
        channel.setMethodCallHandler(null)
        thread.shutdown()
    }

    private fun answer(call: MethodCall): String? {
        val service = call.argument<String>("service")!!
        val alias = if (call.argument<Boolean>("trial")!!) "dev.foldbots.app.trial" else "dev.foldbots.app.credential"
        val name = MessageDigest.getInstance("SHA-256").digest("$alias $service".toByteArray())
        val file = File(folder, name.joinToString("") { "%02x".format(it) })
        return when (call.method) {
            "read" -> if (file.exists()) read(file, alias, service) else null
            "write" -> null.also { write(file, alias, service, call.argument<String>("text")!!) }
            "forget" -> null.also { forget(file) }
            else -> error("no such call")
        }
    }

    private fun read(file: File, alias: String, service: String): String {
        val bytes = file.readBytes()
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.DECRYPT_MODE, keyOf(alias)!!, GCMParameterSpec(TAG_BITS, bytes, 0, NONCE_BYTES))
        cipher.updateAAD(service.toByteArray())
        return String(cipher.doFinal(bytes, NONCE_BYTES, bytes.size - NONCE_BYTES))
    }

    private fun write(file: File, alias: String, service: String, text: String) {
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.ENCRYPT_MODE, keyOf(alias) ?: madeKey(alias))
        check(cipher.iv.size == NONCE_BYTES)
        cipher.updateAAD(service.toByteArray())
        val sealed = cipher.iv + cipher.doFinal(text.toByteArray())
        if (!folder.isDirectory) {
            check(folder.mkdirs())
            sync(folder.parentFile!!)
        }
        val fresh = File(folder, "${file.name}.new")
        FileOutputStream(fresh).use {
            it.write(sealed)
            it.fd.sync()
        }
        Os.rename(fresh.path, file.path)
        sync(folder)
    }

    private fun forget(file: File) {
        val fresh = File(folder, "${file.name}.new") // Of a write that never ended.
        for (each in listOf(file, fresh)) check(!each.exists() || each.delete())
        if (folder.isDirectory) sync(folder)
    }

    private fun sync(folder: File) {
        val open = Os.open(folder.path, OsConstants.O_RDONLY, 0)
        try {
            Os.fsync(open)
        } finally {
            Os.close(open)
        }
    }

    private fun keyOf(alias: String): SecretKey? =
        KeyStore.getInstance(KEYSTORE).apply { load(null) }.getKey(alias, null) as SecretKey?

    private fun madeKey(alias: String): SecretKey {
        val of = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).apply { init(of) }.generateKey()
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val CIPHER = "AES/GCM/NoPadding"
        const val NONCE_BYTES = 12
        const val TAG_BITS = 128
    }
}
