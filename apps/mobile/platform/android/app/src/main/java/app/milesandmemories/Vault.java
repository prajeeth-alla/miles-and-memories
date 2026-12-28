package app.milesandmemories;

import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.nio.ByteBuffer;
import java.util.Arrays;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;

/** Encrypts with a key that never leaves this phone's keystore, so a copy of the app's files is worth nothing. */
final class Vault {
    private static final String STORE = "AndroidKeyStore";
    private static final String SESSION = "session";
    private static final String DOCUMENTS = "documents";
    private static final String CIPHER = "AES/GCM/NoPadding";
    private static final int NONCE = 12;

    private Vault() {}

    static byte[] seal(byte[] secret) throws Exception {
        return seal(secret, key(SESSION));
    }

    static byte[] unseal(byte[] both) throws Exception {
        return unseal(both, key(SESSION));
    }

    /**
     * For files. The keystore is slow with megabytes, so each file has a key of its own, and the keystore encrypts only that.
     * It comes first, after its length in two bytes.
     */
    static byte[] sealFile(byte[] content) throws Exception {
        KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES);
        generator.init(256);
        SecretKey own = generator.generateKey();
        byte[] sealedKey = seal(own.getEncoded(), key(DOCUMENTS));
        byte[] sealed = seal(content, own);
        return ByteBuffer.allocate(2 + sealedKey.length + sealed.length)
                .putShort((short) sealedKey.length)
                .put(sealedKey)
                .put(sealed)
                .array();
    }

    static byte[] unsealFile(byte[] file) throws Exception {
        ByteBuffer parts = ByteBuffer.wrap(file);
        int length = file.length < 2 ? -1 : parts.getShort();
        if (length < 0 || length > parts.remaining()) {
            throw new GeneralSecurityException("too short");
        }
        byte[] sealedKey = new byte[length];
        parts.get(sealedKey);
        byte[] sealed = new byte[parts.remaining()];
        parts.get(sealed);
        return unseal(sealed, new SecretKeySpec(unseal(sealedKey, key(DOCUMENTS)), KeyProperties.KEY_ALGORITHM_AES));
    }

    private static byte[] seal(byte[] secret, SecretKey key) throws Exception {
        Cipher cipher = Cipher.getInstance(CIPHER);
        cipher.init(Cipher.ENCRYPT_MODE, key);
        byte[] nonce = cipher.getIV();
        byte[] sealed = cipher.doFinal(secret);
        byte[] both = Arrays.copyOf(nonce, NONCE + sealed.length);
        System.arraycopy(sealed, 0, both, NONCE, sealed.length);
        return both;
    }

    private static byte[] unseal(byte[] both, SecretKey key) throws Exception {
        if (both.length <= NONCE) {
            throw new GeneralSecurityException("too short");
        }
        Cipher cipher = Cipher.getInstance(CIPHER);
        cipher.init(Cipher.DECRYPT_MODE, key, new GCMParameterSpec(128, both, 0, NONCE));
        return cipher.doFinal(both, NONCE, both.length - NONCE);
    }

    private static synchronized SecretKey key(String name) throws Exception {
        KeyStore store = KeyStore.getInstance(STORE);
        store.load(null);
        SecretKey known = (SecretKey) store.getKey(name, null);
        if (known != null) {
            return known;
        }
        KeyGenerator generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE);
        generator.init(new KeyGenParameterSpec.Builder(
                        name, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build());
        return generator.generateKey();
    }
}
