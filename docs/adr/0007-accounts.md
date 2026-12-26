# 7. Signing in with a code from an e-mail

Status: accepted, December 2026

## Decision

- **No passwords.** A code of 6 digits goes to the address, and whoever enters it is signed in. The first time creates the account. Nothing can be reused from another site or forgotten, and recovery is the same as signing in.
- A code works once, for 10 minutes and 5 attempts, and only together with the random challenge that the asking device got. So nobody can use up someone else's attempts. An address gets 5 codes an hour. Guessing at one address all day succeeds once in about 1,600 days.
- The answer to "send a code" is the same with and without an account, so it tells nobody who has one.
- **Sessions are random tokens** of 256 bits. The database has only their SHA-256, and a look-up decides on each request, so signing out counts at once. A session ends after 90 days without use.
- On Android a key in the phone's keystore encrypts the token, on iOS it is in the keychain. It is not in the database, so no backup takes it to another phone.
- The app refuses to be built with a server address that isn't `https`, but for the PC it is developed on. The server refuses to send mail unencrypted.
- **Nothing waits for an account.** Trips stay on the phone, signed in or not, until there is sync.

## Consequences

- Without an e-mail service nobody signs in. In development `MM_MAIL=log` writes the message to the server's log.
- Whoever reads someone's e-mail can sign in as them, as with any password that can be reset.
- Anyone can make 5 messages an hour arrive at an address, and block its sign-in for that hour.
- **Before the server is public,** what stands in front of it must limit requests by IP address: the server itself counts only by e-mail address.
- Google and Apple sign-in need credentials of the owner's, and will end in the same sessions. An app with Google sign-in in the App Store has to offer Apple's or an equal one too.
