# COSORI air fryers

Open **Settings → Add-ons → COSORI · VeSync → Set up**. Sign in with the email and password of the account that owns the fryer. Enter the two-letter account country if it differs from DE. Hydrogen stores the password in the local add-on settings database and hides it in API responses. Protect that database and its backups.

The connection line lists supported model numbers after cloud discovery. The Home card shows one or two baskets, set temperature and estimated time remaining. The countdown uses the latest cloud reading and updates locally between polls. Drawer status and program state depend on firmware. The target is not a measurement of internal temperature.

Start cooking on the appliance. Admins can confirm **End cooking** for a running basket. Check the appliance if a command cannot be confirmed. A transition from cooking to finished generates an in-app notification and a cooking_finished event on the basket status sensor. Automations can also use sensor states such as Cooking, Finished and Drawer open.

## Host requirements

The installed add-on uses Hydrogen MQTT and the VeSync cloud. For a new host, install the marketplace package first, then prepare its Python runtime from the Hydrogen repository root before enabling it.

```sh
python3.13 -m venv integrations/vesync/.venv
integrations/vesync/.venv/bin/python -m pip install ./sdk/python -r integrations/vesync/requirements.txt
```

The add-on only discovers air fryers supported by the pinned pyvesync release. It does not import unrelated VeSync devices.
