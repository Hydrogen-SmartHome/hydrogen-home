# Add-on marketplace

[Official packages](https://github.com/Hydrogen-SmartHome/hydrogen-addons) &nbsp; | &nbsp; [Build a package](https://github.com/Hydrogen-SmartHome/hydrogen-addon-template) &nbsp; | &nbsp; [Hydrogen](../)

The [official add-ons repository](https://github.com/Hydrogen-SmartHome/hydrogen-addons) builds and publishes the catalog. For new packages start with the [template](https://github.com/Hydrogen-SmartHome/hydrogen-addon-template).

## Choose the catalog

Hydrogen fetches the official GitHub release when an admin browses or installs. If unavailable, it uses the bundled snapshot. Set `H2_MARKETPLACE_REPO=bundled` for offline use or `owner/repository` for a trusted custom publisher. Custom sources fail closed. Downloading requires curl. The stock distroless image lacks curl and add-on runtimes.

## Refresh the offline snapshot

To update the offline snapshot, copy the reviewed catalog.json from the official repository here and run `cargo test -p hydrogen --lib addons`. Keep the snapshot in sync with supported package versions. The catalog digest detects changes between browsing and installing. It does not authenticate publishers.

## Runtime and backups

See [installation and dependencies](https://github.com/Hydrogen-SmartHome/hydrogen-docs/blob/main/addons.md). Local installations under integrations are ignored by Git. Back up the entire installation including pairing data before upgrading.
