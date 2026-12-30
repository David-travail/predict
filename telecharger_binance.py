#!/usr/bin/env python3
"""Télécharge tout l'historique spot Binance (klines) pour BTC, ETH, SOL, XRP
et produit un CSV fusionné par actif et par intervalle.

Usage : python3 telecharger_binance.py [intervalle ...]
Exemple : python3 telecharger_binance.py 1d 1h
Intervalles possibles : 1m 5m 15m 1h 4h 1d ... (1m = très volumineux)
"""
import io, sys, zipfile, datetime as dt, urllib.request, urllib.error
from pathlib import Path

BASE = "https://data.binance.vision/data/spot"
SYMBOLS = ["BTCUSDT", "ETHUSDT", "SOLUSDT", "XRPUSDT"]
START = {"BTCUSDT": (2017, 8), "ETHUSDT": (2017, 8),
         "XRPUSDT": (2018, 5), "SOLUSDT": (2020, 8)}
COLS = ["open_time", "open", "high", "low", "close", "volume", "close_time",
        "quote_volume", "trades", "taker_buy_base", "taker_buy_quote", "ignore"]
OUT = Path("donnees_binance")


def fetch(url):
    try:
        with urllib.request.urlopen(url, timeout=60) as r:
            return r.read()
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return None
        raise


def rows_from_zip(data):
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        return z.read(z.namelist()[0]).decode().splitlines()


def months(start, end):
    y, m = start
    while (y, m) <= end:
        yield y, m
        m += 1
        if m == 13:
            y, m = y + 1, 1


def main(intervals):
    OUT.mkdir(exist_ok=True)
    today = dt.date.today()
    cur = (today.year, today.month)
    for sym in SYMBOLS:
        for itv in intervals:
            lines, last_day = [], None
            for y, m in months(START[sym], cur):
                if (y, m) == cur:
                    break
                url = f"{BASE}/monthly/klines/{sym}/{itv}/{sym}-{itv}-{y}-{m:02d}.zip"
                data = fetch(url)
                if data is None:
                    continue
                lines += rows_from_zip(data)
                print(sym, itv, f"{y}-{m:02d}", flush=True)
            # mois en cours : fichiers quotidiens
            d = dt.date(cur[0], cur[1], 1)
            while d < today:
                url = f"{BASE}/daily/klines/{sym}/{itv}/{sym}-{itv}-{d}.zip"
                data = fetch(url)
                if data:
                    lines += rows_from_zip(data)
                d += dt.timedelta(days=1)
            path = OUT / f"{sym}_{itv}.csv"
            with open(path, "w") as f:
                f.write(",".join(COLS) + "\n")
                f.write("\n".join(lines) + "\n")
            print("->", path, len(lines), "lignes")


if __name__ == "__main__":
    main(sys.argv[1:] or ["1d", "1h"])
