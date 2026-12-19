# Qoin.me on private QTST

Start both nodes with the v4 launcher. Old QTST blocks and names are invalid. Wallet files and encrypted bundles can be opened. Register the handle again. Only use disposable test credentials.

## Register and back up

1. Launch the desktop as shown in QTST.md. Open QoinLocker. Choose your existing QTST Wallet path and Open, or choose a new filename and Create. Enter your password before each protected operation. Make a regular Back up copy before mining.
2. Enter a handle such as voluntaryistj.qoin.me. The label takes 1–32 lowercase ASCII letters, numbers or internal hyphens. The xn-- prefix is reserved. Registration makes the handle, receive lock and public signing key visible to anyone with the chain.
3. Enter your password and click Register and mine. This mines one block, even with no previous balance. Wait for both 150-second phases and acceptance, click Relay to peer, then check Matching tip. The Use button shows your active handle. If the job was interrupted or the history changed, check Look up before trying again.
4. Set Backup to a new path such as /media/your-user/drive/voluntaryistj.bundle. Enter the wallet password and choose Back up bundle. Wait for verification. Keep a second copy offline and store the password separately. Losing both the password and original access makes recovery impossible. Never upload a wallet or password to a registration service.
5. To test recovery, use a new, unused Wallet filename, keep Backup pointed at the bundle, type the password and click Restore bundle. Check the restored lock against the original and Look up the name. The backup contains the encrypted wallet and name. Chain history, balances and registry ownership come from the current node. Restoration cannot reserve a lost name on another history.

Look up fills the destination with the current receive lock. Compare it against the recipient's trusted lock before signing. This local registry provides no DNS, public internet, mainnet, or cross-network ownership. One name per lock and one lock per name. There is no transfer, renewal or reset. The first valid registration on the selected chain wins. Reorganizations can reverse it. There is no protection against competing registrations in the private lab.

## CLI

From the extracted release with the local nodes running and an existing test wallet, run

```bash
set -e
export PATH="$PWD/bin:$PWD/target/release:$PATH"
NAME=voluntaryistj.qoin.me
OWNER=$(qoinlocker register 38471 alice.wallet "$NAME" register.tx)
frostweaver 38471 "$OWNER" 1 register.tx
icelynx 38471 sync 38472
test "$(qoinlocker resolve 38472 "$NAME")" = "$OWNER"
qoinlocker backup-name 38471 alice.wallet "$NAME" alice.bundle
qoinlocker restore-name alice.bundle recovered.wallet
test "$(qoinlocker address recovered.wallet)" = "$OWNER"
```

Registration consumes the single transaction slot with zero input ID, zero amount and fee, and a zero-padded 32-byte label in the recipient field. The QTST_NAME_V1 signature binds the standard payment fields and recent chain anchor. The record creates no transfer outputs. The existing three-block window applies. QTSTBK01 bundles contain a random 16-byte salt, 24-byte nonce and XChaCha20-Poly1305 authenticated ciphertext over the label and original encrypted 4096-byte wallet. The tag identifies the format and is authenticated. Argon2id uses the same parameters as the wallet. Use restore-name for offline recovery. New files use owner-only permissions and existing files are never overwritten.
