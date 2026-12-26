# RustyManga sync

[Русский](README.ru.md)

## Pair a phone and PC

Connect both devices to the same trusted local network. The PC can use Ethernet. On the PC, open the sources panel and display the pairing QR code. On Android, open **Settings → Sync → Computer**, scan the code, check the address and confirm.

Keep RustyManga open on the PC for direct sync. If the IP address changes, pair again. The code disappears after two minutes, but access stays active until you disconnect the phone on the PC. That closes the port and removes the key.

## Local account

Each account uses its own directory and port. From the project root, run the server in PowerShell.

```powershell
cargo run --locked -p library-bridge --bin library-server -- "$env:LOCALAPPDATA\RustyMangaServer\reader" 192.168.1.20:41828
```

Replace the example address with the server’s local IPv4 address. Use a stable address and the same directory on subsequent launches. The server reads its saved address from the key file.

Open the generated `account.rmkey` in the sources panel on Windows. On the phone, scan the account QR code under **Settings → Sync → Account**.

Direct sync and account sync can run together. Android syncs directly first, then checks the server. If both sides changed a reading position since the last sync, the server’s position wins. Offline edits stay local until the next sync.

## What syncs

Reading positions, favorites, folders, statuses, title subscriptions and bookmarks sync between devices. Site sessions and downloaded pages stay on each device. Android requests a sync at startup and after reading. Tap **Refresh** to sync manually.

## Access

The key and QR code grant full access to the library. Keep the server directory in your private profile, separate from the app directory. Keep QR codes and keys private and keep the port off the public internet.

To revoke access, stop the server, move `account.rmkey` to a secure archive and restart with the same arguments. Preserve `library.rmsync`, which contains your library. Pair your devices again with the new key.
