# Hydrogen add-on marketplace

Open **Settings → Add-on marketplace → Browse** as an administrator. The built-in catalog works offline. Install copies the source into the add-on directory and registers it immediately. Configure dependencies before enabling under Add-ons. HomeKit requires Node 22 and `npm ci` in the installed homekit folder. Uptime log uses Python 3.

## Publish from GitHub

1. Push this project to a public GitHub repository you control.
2. Run **Actions → Publish add-on marketplace → Run workflow** on the default branch. Pushing a tag matching `marketplace-v*` also publishes. The workflow needs permission to write release assets.
3. Set `H2_MARKETPLACE_REPO=owner/repository` on the Hydrogen server and restart it. Use a host with curl available on PATH and a writable integrations directory, or set H2_ADDONS_DIR. The stock distroless image lacks curl and the example runtimes.
4. Browse again. The repository link identifies the active source. Hydrogen retrieves the public catalog from the GitHub release tagged `marketplace`. If GitHub is unavailable, the UI shows an error. Unset the variable to use the bundled snapshot.

Only use repositories you trust. Add-ons run with the server's permissions. The SHA-256 digest checks that the catalog has not changed between browsing and installing. It does not authenticate the publisher. Existing directories are never intentionally replaced. Updates and removal are manual.

## Contribute an add-on

Add a folder with addon.json and its source files. List each public UTF-8 file explicitly in build.py and choose a unique ID and version. Keep files at the top level, with no secrets or runtime data. The entire catalog must fit within 2 MiB. Run `python3 marketplace/build.py` from the repository root and include the updated catalog.json in your pull request. Review the generated diff before publishing.
