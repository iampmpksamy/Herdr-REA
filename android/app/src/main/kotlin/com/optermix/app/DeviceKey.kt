package com.optermix.app

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.Signature
import java.security.spec.ECGenParameterSpec

/**
 * The phone's Hub key (decision 7 in docs/MILESTONE-10-PLAN.md): ECDSA P-256 in Android Keystore,
 * never exportable. S0 only checks that the device can make, use and protect such a key.
 */
object DeviceKey {
    private const val STORE = "AndroidKeyStore"

    data class Check(val p256: String, val ed25519: String)

    fun selfTest(): Check = Check(p256 = checkP256(), ed25519 = checkEd25519())

    private fun checkP256(): String = runCatching {
        val alias = "optermix-s0-p256"
        val gen = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, STORE)
        gen.initialize(
            KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN or KeyProperties.PURPOSE_VERIFY)
                .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
                .setDigests(KeyProperties.DIGEST_SHA256)
                .build(),
        )
        val pair = gen.generateKeyPair()
        val msg = "rea-mobile-req.v1\ns0".toByteArray()
        val sig = Signature.getInstance("SHA256withECDSA").run { initSign(pair.private); update(msg); sign() }
        val ok = Signature.getInstance("SHA256withECDSA").run { initVerify(pair.public); update(msg); verify(sig) }
        val info = KeyFactory.getInstance(pair.private.algorithm, STORE).getKeySpec(pair.private, KeyInfo::class.java)
        KeyStore.getInstance(STORE).apply { load(null) }.deleteEntry(alias)
        "sign+verify=${if (ok) "ok" else "FAIL"}, level=${level(info.securityLevel)}, " +
            "fingerprint=${Fingerprint.of(pair.public.encoded)}"
    }.getOrElse { "error: ${it.javaClass.simpleName}: ${it.message}" }

    private fun checkEd25519(): String = runCatching {
        val alias = "optermix-s0-ed25519"
        val gen = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, STORE)
        gen.initialize(
            KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
                .setAlgorithmParameterSpec(ECGenParameterSpec("ed25519"))
                .setDigests(KeyProperties.DIGEST_NONE)
                .build(),
        )
        val pair = gen.generateKeyPair()
        val msg = "rea-mobile-req.v1\ns0".toByteArray()
        val sig = Signature.getInstance("Ed25519").run { initSign(pair.private); update(msg); sign() }
        val ok = Signature.getInstance("Ed25519").run { initVerify(pair.public); update(msg); verify(sig) }
        val info = KeyFactory.getInstance(pair.private.algorithm, STORE).getKeySpec(pair.private, KeyInfo::class.java)
        KeyStore.getInstance(STORE).apply { load(null) }.deleteEntry(alias)
        "sign+verify=${if (ok) "ok" else "FAIL"}, level=${level(info.securityLevel)}"
    }.getOrElse { "not supported (${it.javaClass.simpleName})" }

    private fun level(l: Int) = when (l) {
        KeyProperties.SECURITY_LEVEL_STRONGBOX -> "strongbox"
        KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT -> "tee"
        KeyProperties.SECURITY_LEVEL_SOFTWARE -> "SOFTWARE"
        else -> "unknown($l)"
    }
}
