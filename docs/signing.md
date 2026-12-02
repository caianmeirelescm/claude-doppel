# Signing: "Doppel Local Signing"

Doppel signs every instance it builds. The default identity is **Doppel Local Signing**, a self-signed
code-signing certificate that is generated on the user's own Mac, on request, and reused for every instance and
every rebuild. No certificate from the Doppel developer is ever used or shipped.

## Why a stable identity matters

macOS stores a *code requirement* for every privacy permission (TCC: Screen Recording, Accessibility,
Microphone, ...). Signed with a certificate, the designated requirement of an instance is

```
identifier "<bundle id>" and certificate leaf = H"<sha1 of the certificate>"
```

which survives rebuilds, so the permissions persist. An ad-hoc signature has a `cdhash` requirement that changes
with every build, so macOS asks again each time. The certificate therefore has to be long-lived (20 years) and
must never be regenerated silently: replacing it changes every designated requirement, and the permissions have
to be granted again. `doppel signing setup` refuses to replace a usable certificate; replacing an expiring or
expired one needs the explicit `--renew` flag (or the "Create a new certificate" button), and says what it costs.

## Choices

| Setting                   | When to use it                                                                       |
| ------------------------- | ------------------------------------------------------------------------------------ |
| `doppel-local` (default)  | Recommended. No Apple account needed.                                                |
| `identity:<name-or-sha1>` | You have an Apple Development (or other) certificate and prefer it.                  |
| `adhoc`                   | Last resort. Warns everywhere: macOS will not keep the privacy permissions.          |

```
doppel signing status [--json]            state of the certificate and whether builds can sign
doppel signing setup [--yes] [--renew]    create the certificate, or add its trust again
doppel signing use <doppel-local|adhoc|identity:<sha1>>   same as `doppel settings set signing`
```

Creation is **always explicit** and user-initiated: the "Set up signing" button (Settings, and the first-run step
when there are no instances) or `doppel signing setup`. Nothing creates it in the background. `setup` explains
what it will do ("A certificate named "Doppel Local Signing" will be created in your login keychain and trusted
for code signing ... macOS will ask for your password once.") and asks for confirmation unless `--yes`.

States (`doppel signing status --json` -> `local.state`):

| State       | Meaning                                                              | What to do                               |
| ----------- | -------------------------------------------------------------------- | ---------------------------------------- |
| `missing`   | No certificate with that name.                                       | `doppel signing setup`                   |
| `present`   | In the keychain and valid for code signing.                          | Nothing.                                 |
| `untrusted` | In the keychain, but macOS does not trust it for code signing.       | `doppel signing setup` (trust only).     |
| `expiring`  | Fewer than 90 days left, or already expired (`days_left <= 0`).      | `doppel signing setup --renew`.          |

Building with `doppel-local` while it is `missing` or `untrusted` fails before anything is copied, with an error
that points to `doppel signing setup`. `doppel doctor` reports the same.

## The recipe

Implemented in `crates/doppel-platform/src/macos/local_cert.rs`.

1. **Generate in memory** an ECDSA P-256 key and a self-signed certificate (`rcgen` on `ring`): subject
   `CN=Doppel Local Signing`, `basicConstraints CA:FALSE`, `keyUsage digitalSignature`,
   `extendedKeyUsage codeSigning`, valid from yesterday for 20 years.
2. **Wrap** key and certificate in a PKCS#12 (`p12` crate: PBE-SHA1-3DES, which `security import` accepts) with a
   random 128-bit one-time password that only lives in this process.
3. **Import** it. The PKCS#12 is written to a private temporary folder (mode 0700, file mode 0600) only for the
   duration of the command, and the folder is deleted right after:

   ```
   /usr/bin/security import <file> -k <keychain> -P <one-time password> -x -T /usr/bin/codesign
   ```

   `-x` makes the private key non-extractable; `-T /usr/bin/codesign` lets `codesign` use the key without a
   prompt. The login keychain is `security login-keychain`; tests pass a temporary keychain.
4. **Trust** it for code signing in the user trust domain (this is the step that shows the macOS password dialog):

   ```
   /usr/bin/security add-trusted-cert -r trustRoot -p codeSign -k <keychain> <certificate.der>
   ```

   The file holds only the *public* certificate (DER), in the same private temporary folder.
5. **Verify** with `security find-identity -p codesigning`: the identity must now be valid.

Reading the state never exports key material. Only the public certificate named "Doppel Local Signing" is read
back (`security find-certificate -a -Z -p -c "Doppel Local Signing"`), to find its expiry (`openssl x509
-enddate`) and, when repairing the trust, to hand it to `add-trusted-cert`. Every tool is started by absolute
path with a timeout; the trust step waits up to 10 minutes for the dialog.

### Choice of tools

* **`rcgen` + `p12` (pure Rust)** instead of `/usr/bin/openssl` (LibreSSL 3.3.6): the key never touches the disk as
  a PEM, there is no dependency on a command whose options differ between LibreSSL and OpenSSL, and the
  certificate parameters are testable in-process. `ring` cannot generate RSA keys, so the key is ECDSA P-256
  (which `codesign` accepts, see the evidence below).
* `/usr/bin/openssl` is used only to *read* the public certificate (expiry date, PEM to DER), which is present on
  every macOS.

### What is stored where

* The key and certificate live in the login keychain, nowhere else. No password is stored: the PKCS#12 password is
  random, one-time and discarded; the keychain password is never touched.
* The one-time password is visible in the argument list of `security import` for a fraction of a second (the tool
  has no other way to take it without a dialog). The file it opens is private and deleted right after.
* Nothing generated is ever written to the repository.

## Evidence

All of this was obtained with a **temporary keychain** (`security create-keychain` into a temporary folder, used
only through explicit keychain arguments and `codesign --keychain`, deleted with `security delete-keychain`
afterwards). The user's keychain search list was compared before and after and did not change.

### `create-keychain` does not touch the search list

```
$ security list-keychains -d user          (before)
    "~/Library/Keychains/login.keychain-db"
$ security create-keychain -p <random> $TMP/doppel-test.keychain-db
$ security list-keychains -d user          (after: identical)
    "~/Library/Keychains/login.keychain-db"
```

### Import works, but an untrusted certificate is not a "valid identity"

```
$ security import <pkcs12> -k $TMP/doppel-test.keychain-db -P <one-time> -T /usr/bin/codesign
1 identity imported.
$ security find-identity -p codesigning $TMP/doppel-test.keychain-db
  Matching identities
  1) B45B9DE4...A349F "Doppel Local Signing" (CSSMERR_TP_NOT_TRUSTED)
  Valid identities only
     0 valid identities found
$ security find-identity -v -p codesigning $TMP/doppel-test.keychain-db
     0 valid identities found
```

### Is trust strictly required? What was tested

* **`codesign` signs with the untrusted identity** when the keychain is given explicitly (by SHA-1 or by name):

  ```
  $ codesign --force --keychain $TMP/doppel-test.keychain-db --sign B45B9DE4...A349F true-copy
  true-copy: replacing existing signature          (exit 0, no prompt)
  $ codesign -d -r- true-copy
  designated => identifier true-copy and certificate leaf = H"b45b9de42b82fabfe7679e5eb75e6746550a349f"
  $ codesign -v --strict true-copy                 (exit 0)
  $ codesign -v -R='<the designated requirement>' true-copy        (exit 0)
  $ codesign -v -R='identifier true-copy and certificate leaf = H"0000...0000"' true-copy
  test-requirement: code failed to satisfy specified code requirement(s)   (exit 3)
  ```

  A copy of `/usr/bin/true` re-signed this way still runs (exit 0).
* **`find-identity -v` does not list it** until it is trusted for code signing (above). Doppel's own status and
  build resolution use this listing, so an untrusted certificate is reported as `untrusted` and builds with
  `doppel-local` refuse it with a clear message. This is the conservative choice; see "Open questions".
* Without `--keychain`, `codesign` looks the identity up in the user's keychain search list, which a temporary
  keychain is not in: `B45B...: no identity found`. Doppel's builds use the search list in real use (the identity is
  in the login keychain) and `codesign --keychain` only in tests.

### Does `codesign` prompt for key access?

Yes, unless the key was imported with `-T /usr/bin/codesign`:

```
$ security import <pkcs12> -k $TMP/no-t.keychain-db -P <one-time>        # no -T
$ timeout 20 codesign --force --keychain $TMP/no-t.keychain-db --sign <sha1> true-copy
true-copy: replacing existing signature          (hangs on the access prompt: killed by `timeout`, exit 124)
$ security import <pkcs12> -k $TMP/x.keychain-db -P <one-time> -x -T /usr/bin/codesign
$ codesign --force --keychain $TMP/x.keychain-db --sign <sha1> true-copy # exit 0, no prompt
```

`-x` (non-extractable key) does not stop `codesign` from signing. Signing with a *locked* keychain was not tried,
because it would pop a macOS dialog; the login keychain is normally unlocked in a user session.

### The generated certificate

```
$ openssl x509 -in <cert> -noout -text        (excerpt)
    Signature Algorithm: ecdsa-with-SHA256
    Subject: CN=Doppel Local Signing
    Not After : Dec  2 2046 GMT              (20 years)
    Public Key Algorithm: id-ecPublicKey, prime256v1
    X509v3 Key Usage: critical  Digital Signature
    X509v3 Extended Key Usage: Code Signing
    X509v3 Basic Constraints: CA:FALSE
```

### Integration tests (temporary keychain, `--ignored`)

`crates/doppel-platform/tests/local_signing.rs`:

```
$ cargo test -p doppel-platform --test local_signing -- --ignored --test-threads=1 --nocapture
test a_local_identity_is_created_and_signs_a_binary ... created identity 9827...BB96
expires 2046-12-02
designated requirement: identifier "true-copy" and certificate leaf = H"982724402bde32ce7315ff876cc42e46beadbb96"
ok
test an_instance_signed_with_the_local_identity_satisfies_its_designated_requirement ...
instance designated requirement: identifier "com.anthropic.claudefordesktop.doppel.doppel-test" and certificate leaf = H"71145461266ea9cab8a69bdc8f3cc470f149d9a3"
ok
test result: ok. 2 passed
```

The second test builds a real instance in a temporary folder (cloned from the installed Claude app, AMFI smoke
test on), signed with the temporary identity, and checks that `Claude-bin` satisfies the bundle's designated
requirement (`codesign -v -R=<DR>`) and that the requirement contains the certificate leaf hash. It also checks
that `DoppelLocal` is refused with the "run `doppel signing setup`" error while the certificate is untrusted. The
temporary keychain is deleted at the end (`security delete-keychain`).

### Not tested here (needs the user's real keychain and password)

* `security add-trusted-cert ... -k <login keychain> <cert.der>` itself: it writes the user trust settings and shows
  an authorization dialog, so it was never run. Its flags were checked against `security add-trusted-cert -h`, and
  it was run against a non-existent file (it fails reading the file, i.e. after option parsing and before any
  prompt).
* That `find-identity -v` lists the identity after the trust step, and that builds through the search list sign
  without any prompt (key imported with `-T /usr/bin/codesign` into an unlocked login keychain).

## Open questions

* **Is trust needed to *sign*?** Not when the keychain is given explicitly (evidence above). Whether `codesign`
  finds an untrusted identity through the search list was not tested (it would need the identity in the search
  list). Doppel requires trust today, as decided; if the dialog is cancelled the user stays blocked until they run
  the setup again. Relaxing this later is a one-line change in `sign::resolve_identity` if the real run shows
  that signing works untrusted.

## First real run (what the user will see)

1. `doppel signing setup` (or the "Set up signing" button). Doppel explains the plan and asks to continue.
2. A macOS dialog titled like "You are making changes to your Certificate Trust Settings" asks for the login
   password, once.
3. `doppel signing status` shows `Doppel Local Signing  ready (<sha1>, valid until <date>)`; `doppel doctor` passes
   the "signing identity" check.
4. Build or rebuild an instance. If macOS shows a prompt about `codesign` using the key, choose "Always Allow".

## Removing it

Doppel never deletes the certificate. To remove it by hand: open Keychain Access, select the **login** keychain,
search for "Doppel Local Signing", delete the certificate and its private key (deleting the certificate removes its
trust setting too). Instances signed with it keep working, but a new certificate has a different identity, so macOS
will ask again for their privacy permissions.
