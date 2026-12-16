"""A local availability log. Rotate at 5 MB."""
import csv
import time
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

log = Path("uptime.csv")
while True:
    start = time.monotonic()
    try:
        with urllib.request.urlopen("http://127.0.0.1:8123/api/health", timeout=5) as response:
            status = response.status
    except OSError:
        status = "offline"
    elapsed = round((time.monotonic() - start) * 1000)
    if log.exists() and log.stat().st_size >= 5_000_000:
        log.replace("previous.csv")
    with log.open("a", newline="") as stream:
        csv.writer(stream).writerow([datetime.now(timezone.utc).isoformat(), status, elapsed])
    time.sleep(60)
