package com.optermix.app.device

import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import com.optermix.app.core.B64u
import com.optermix.app.core.Ecdsa
import com.optermix.app.core.Fingerprint
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec

/**
 * This device's Hub key (ADR-21, owner decision 7): ECDSA P-256 in Android Keystore. The private
 * key is generated inside the device's secure hardware and cannot be exported; this class only
 * asks the Keystore to sign. A key the Keystore keeps in software is refused: the app does not
 * pair with one.
 */
class DeviceKey private constructor(private val privateKey: PrivateKey, publicKey: ECPublicKey) {
    /** The 65-byte uncompressed point, the wire form of the public key. */
    val publicPoint: ByteArray = Ecdsa.point(publicKey.w.affineX, publicKey.w.affineY)
    val publicB64u: String = B64u.encode(publicPoint)

    /** What this screen and the Hub's web app both show at pairing. */
    val fingerprint: String = Fingerprint.of(publicPoint)

    /** `android-strongbox` or `android-tee`; throws when the key is not in secure hardware. */
    val keyStore: String by lazy {
        val info = KeyFactory.getInstance(privateKey.algorithm, STORE).getKeySpec(privateKey, KeyInfo::class.java)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            when (info.securityLevel) {
                KeyProperties.SECURITY_LEVEL_STRONGBOX -> "android-strongbox"
                KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT, KeyProperties.SECURITY_LEVEL_UNKNOWN_SECURE -> "android-tee"
                else -> throw SoftwareKeyException()
            }
        } else {
            // Android 10 and 11 say only whether the key is inside secure hardware, not which kind:
            // a key that is, is reported as the trusted environment; one that is not, is refused.
            @Suppress("DEPRECATION")
            if (info.isInsideSecureHardware) "android-tee" else throw SoftwareKeyException()
        }
    }

    /** b64u of the 64-byte `r || s` signature (ECDSA P-256, SHA-256) of `message`. */
    fun sign(message: String): String {
        val der = Signature.getInstance("SHA256withECDSA").run {
            initSign(privateKey)
            update(message.toByteArray())
            sign()
        }
        return B64u.encode(Ecdsa.derToRaw(der))
    }

    /** This device keeps keys in software only: pairing is refused. */
    class SoftwareKeyException : Exception("This device cannot keep the key in secure hardware")

    companion object {
        private const val STORE = "AndroidKeyStore"
        private const val ALIAS = "optermix-hub-device-key"

        private fun store(): KeyStore = KeyStore.getInstance(STORE).apply { load(null) }

        /** The key of this device's pairing, if there is one. */
        fun load(): DeviceKey? {
            val entry = runCatching { store().getEntry(ALIAS, null) as? KeyStore.PrivateKeyEntry }.getOrNull() ?: return null
            val public = entry.certificate.publicKey as? ECPublicKey ?: return null
            return DeviceKey(entry.privateKey, public)
        }

        /**
         * A new key for a new pairing (any earlier one is deleted first). It never asks for a
         * prompt per use, and it is checked once by signing before anything is sent.
         *
         * Not "unlocked device required": on the owner's Galaxy Tab A8 (Keymaster 4.0) such a key
         * is generated but then refuses to sign ("User not authenticated"). The key is still
         * generated in, and never leaves, the device's secure hardware.
         */
        fun create(): DeviceKey {
            delete()
            val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_SIGN)
                .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
                .setDigests(KeyProperties.DIGEST_SHA256)
                .build()
            KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, STORE).apply { initialize(spec) }.generateKeyPair()
            val key = load() ?: error("the Keystore did not keep the new key")
            runCatching {
                key.keyStore
                key.sign("optermix key check")
            }.onFailure {
                delete()
                throw it
            }
            return key
        }

        fun delete() {
            runCatching { store().deleteEntry(ALIAS) }
        }
    }
}
