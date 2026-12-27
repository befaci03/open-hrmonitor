# Running the server

`hrmonitor` is a single file without dependencies. Copy it anywhere and start it.

- [Get it](#get-it)
- [Options](#options)
- [Start it automatically](#start-it-automatically)
- [Backups](#backups)
- [Update](#update)
- [Lost password](#lost-password)
- [Using it away from home](#using-it-away-from-home)
- [Uninstall](#uninstall)

## Get it

Every version on the [releases page](https://github.com/befaci03/open-hrmonitor/releases) has these files:

| File | For |
| --- | --- |
| `open-hrmonitor-windows-x64.zip` | Windows 10 and newer |
| `open-hrmonitor-macos-arm64.tar.gz`, `-macos-x64.tar.gz` | Macs with Apple chips, and with Intel chips |
| `open-hrmonitor-linux-x64.tar.gz`, `-linux-arm64.tar.gz` | Linux with glibc 2.35 or newer, such as Ubuntu 22.04, Debian 12 or a Raspberry Pi with a 64-bit system |
| `open-hrmonitor.streamDeckPlugin` | OpenDeck and Stream Deck, on all of these |
| `open-hrmonitor-watch.apk`, `open-hrmonitor-phone.apk` | Wear OS watches and Android phones |
| `open-hrmonitor-tizen.zip` | Older Galaxy watches. You have to [sign it yourself](../tizen/README.md). |

Unpack the one for your computer and start `hrmonitor` in a terminal. `hrm-simulator` next to it stands in for a
watch.

The programs are not signed with a paid certificate, so your system may warn you the first time:

- **Windows**: choose **More info**, then **Run anyway**.
- **macOS**: run `xattr -d com.apple.quarantine hrmonitor hrm-simulator` in the unpacked folder.

To check that a file really was built from this repository, run
`gh attestation verify <file> --repo befaci03/open-hrmonitor` with the [GitHub CLI](https://cli.github.com).
`SHA256SUMS` has the checksums.

If something is missing there, [build it yourself](../README.md#build).

## Addresses

| From | Open |
| --- | --- |
| The computer that runs the server | `http://localhost:7373` |
| Another device on your network | The address printed at startup, such as `http://192.168.1.20:7373` |
| The same, without looking it up | `http://open-hrmonitor.local:7373`, if the device supports mDNS. Most do. |

Your router may give the computer a new address some day, and widget links with the old one then stop
working. Reserve the address in the router, or use `localhost` in OBS when it runs on the same computer.

## Options

| Option | Environment | |
| --- | --- | --- |
| `--bind` | `HRM_BIND` | Address, IP or port to listen on. `0.0.0.0:7373` by default, which is the whole network. |
| `--data-dir` | `HRM_DATA_DIR` | Folder of the database |
| `--behind-proxy` | `HRM_BEHIND_PROXY` | Trust an HTTPS reverse proxy that runs in a container or on another computer |
| `--allow-public-http` | `HRM_ALLOW_PUBLIC_HTTP` | Answer the internet without HTTPS. Better not. |
| `--sources-url` | `HRM_SOURCES_URL` | List of known [widget galleries](../service/README.md), if you keep your own. The dashboard treats this one as ours, without a warning. |
| `--no-mdns` | `HRM_NO_MDNS` | Do not announce the server on the network. Devices then need its address. |

`RUST_LOG=debug` makes it tell more about what it is doing.

Everything is kept in one file, `hrmonitor.db`. Unless you choose another folder, it is in:

| System | Folder |
| --- | --- |
| Linux | `~/.local/share/open-hrmonitor` |
| macOS | `~/Library/Application Support/open-hrmonitor` |
| Windows | `%APPDATA%\open-hrmonitor\data` |

## Start it automatically

### Linux with systemd

Copy the server to `~/.local/bin`, or let CMake do it if you built it:

```sh
cmake --install build --prefix ~/.local
```

Save this as `~/.config/systemd/user/hrmonitor.service`:

```ini
[Unit]
Description=Open HR Monitor

[Service]
ExecStart=%h/.local/bin/hrmonitor
Restart=on-failure
NoNewPrivileges=true

[Install]
WantedBy=default.target
```

Then:

```sh
systemctl --user daemon-reload
systemctl --user enable --now hrmonitor
journalctl --user -u hrmonitor    # the setup link is in here on the first start
```

It starts when you log in. On a computer nobody logs in to, such as a home server, run
`loginctl enable-linger` once.

### Windows

Press <kbd>Win</kbd>+<kbd>R</kbd>, enter `shell:startup` and put a shortcut to `hrmonitor.exe` in the
folder that opens.

## Backups

```sh
hrmonitor backup copy.db
```

This is safe while the server runs. The file holds everything: account, devices, widgets, pictures,
readings, and automations with their links and your OBS password. Keep it private, because it is not
encrypted. Existing files are never overwritten.

To go back, **stop the server** and run:

```sh
hrmonitor restore copy.db
```

This also works on a new computer. The database that was there before is kept as
`before-restore-….db` in the same folder. Devices that you paired after the backup have to be paired
again.

> Do not restore by copying the file over `hrmonitor.db`. After a crash, SQLite finds leftovers of the
> old database next to it and brings the old contents back, without an error.

For a backup every night, make a folder for them and add a line with `crontab -e`:

```
0 4 * * * ~/.local/bin/hrmonitor backup ~/hrmonitor-backups/$(date +\%F).db
```

If you use `--data-dir`, give it to `backup`, `restore` and `reset-account` as well.

## Update

1. Make a backup.
2. Stop the server, replace the file and start it again. The database is brought up to date by itself.

An older version refuses a database that a newer one has changed. To go back, restore the backup.

Update the apps and the plugin by installing them again over the old ones. They stay paired.

The Android apps from the releases page are signed with another key than those you build yourself. To switch from
one to the other, remove the app first and pair it again.

## Lost password

```sh
hrmonitor reset-account
```

Start the server again and open the new setup link. Devices, widgets and history are kept.

## Using it away from home

On your own network, traffic is plain HTTP. That is fine at home, but not on the internet, so the
server **refuses visitors from the internet** that reach it directly, for example through a forwarded
port. Use one of these instead.

### A VPN

With WireGuard or Tailscale there is nothing to set up here. Use the address of your computer inside
the VPN.

### A reverse proxy with HTTPS

With [Caddy](https://caddyserver.com) on the same computer:

```
hr.example.com {
    reverse_proxy 127.0.0.1:7373
}
```

With nginx, inside a `server` block that already has a certificate:

```nginx
location / {
    proxy_pass http://127.0.0.1:7373;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_set_header Host $http_host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    client_max_body_size 9m;
}
```

Start the server with `--bind 127.0.0.1:7373`, so that the proxy is the only way in, and type
`hr.example.com` as the server address on your devices.

If the proxy runs in a container or on another computer, use `--behind-proxy` and an address that it can
reach instead of `127.0.0.1`. If something looks wrong, the dashboard shows a warning at the top.

## Uninstall

Stop the server, then delete `hrmonitor` and its [data folder](#options). That deletes your history too.
With systemd, run `systemctl --user disable --now hrmonitor` first and delete the service file.
