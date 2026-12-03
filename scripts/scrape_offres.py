#!/usr/bin/env python
"""Cherche des offres d'emploi réelles et écrit le format de GoToWork.

Scrapling est utilisé pour les trois sites du marché français :
  - linkedin : API publique d'invité (pas de compte)
  - indeed   : page rendue par le navigateur (le site bloque le client sans navigateur)
  - wttj     : Welcome to the Jungle (page de résultats, besoin d'une session)

Sortie : JSON {title, company, location, url, description, source},
compatible avec JobPosting côté Rust (gotowork-core).

Usage :
  python scripts/scrape_offres.py --site linkedin --query "react développeur" --location "Paris, France" --pages 2 --out offres.json
  python scripts/scrape_offres.py --site wttj --query react --cookies cookies.json
"""

import argparse
import json
import re
import sys
import time

from scrapling.fetchers import Fetcher, StealthyFetcher

UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120 Safari/537.36"
HEADERS = {"User-Agent": UA, "Accept-Language": "fr"}


def clean(text):
    """Nettoyer le texte d'une carte : espace normalisée, pas de rewriting."""
    if not text:
        return ""
    return re.sub(r"\s+", " ", text).strip()


def unkern(text):
    """Les pages d'offre LinkedIn servent le texte lettre à lettre (« A t t h e »).
    Un texte dont plus de 60 % des cellules sont des lettres isolées est recollé ;
    les doubles espaces, qui marquent les mots dans cette mise en page, deviennent
    un espace. Un texte normal garde le sien."""
    cells = [c for c in text.split(" ") if c]
    if len(cells) >= 20 and sum(1 for c in cells if len(c) == 1) >= len(cells) * 0.6:
        joined = re.sub(r"(.)\s(?!\s)", "\\1", text)
        return re.sub(r"\s+", " ", joined).strip()
    return text


def fetch_get(url, tries=3):
    """LinkedIn répond 429 après quelques requêtes : attendre et réessayer."""
    r = None
    for i in range(tries):
        r = Fetcher.get(url, timeout=30000, headers=HEADERS)
        if r.status != 429:
            return r
        time.sleep(12 * (i + 1))
    return r


def linkedin(query, location, pages=1):
    """L'API d'invité de LinkedIn répond sans compte. `location` est un libellé, pas un geoId."""
    rows = []
    for page in range(pages):
        url = (
            "https://www.linkedin.com/jobs-guest/jobs/api/seeMoreJobPostings/search?"
            + f"keywords={query}&location={location}&start={page * 10}"
        )
        r = fetch_get(url)
        if r.status != 200:
            print(f"linkedin: page {page+1} -> {r.status}", file=sys.stderr)
            continue
        for card in r.css("li"):
            links = [a.attrib.get("href") for a in card.css("a")]
            texts = [clean(t.text) for t in card.css("::text") if t.text.strip()]
            if len(texts) < 4:
                continue
            # la carte répète le titre, puis société, lieu, (mention d'embauche), ancienneté
            title, company, loc = texts[0], texts[2], texts[3]
            job_url = next((h for h in links if "/jobs/view/" in h), None)
            if not job_url:
                continue
            rows.append({
                "title": title,
                "company": company,
                "location": loc,
                "url": job_url.split("?")[0],
                "description": " ".join(t for t in texts[4:] if not re.match(r"^\d+ (day|week|month|year)", t)),
                "source": "linkedin",
            })
        time.sleep(6)
    return rows


def linkedin_description(url):
    """La page d'offre, servie sans compte, porte la description complète."""
    r = fetch_get(url)
    sel = r.css("div.job-description__container, .description__text, div#job-desc")
    if not sel:
        return ""
    part = sel[0]
    return clean(unkern(part.get_all_text(strip=True)))[:4000]


def linkedin_rows(r):
    """La page de recherche connectée : cartes `div.job-search-card`, titre/société/lieu en lignes."""
    rows = []
    seen = set()
    for card in r.css("div.job-search-card, div.job-card-container"):
        a = card.css("a.base-card__full-link, a[href*='/jobs/view/']")
        if not a:
            continue
        job_url = (a[0].attrib.get("href") or "").split("?")[0]
        if not job_url or job_url in seen:
            continue
        seen.add(job_url)
        lines = [clean(t) for t in card.get_all_text(strip=True).split("\n")]
        lines = [t for t in lines if t]
        title = lines[0] if lines else ""
        # la page connectée écrit le titre deux fois, puis société, lieu, date
        company = lines[2] if len(lines) > 2 else ""
        rows.append({
            "title": title,
            "company": company,
            "location": lines[3] if len(lines) > 3 else "",
            "url": job_url if job_url.startswith("http") else "https://www.linkedin.com" + job_url,
            "description": " ".join(lines)[:2000],
            "source": "linkedin",
        })
    return rows


def linkedin_session(query, location, profile, minutes=10):
    """Session LinkedIn avec profil persistant, comme pour WTTJ.

    La page de recherche connectée sert les offres du compte. Si la page renvoie
    l'authwall, la fenêtre est ouverte et on attend que l'utilisateur termine la connexion.
    """
    from urllib.parse import quote
    from scrapling.fetchers import StealthySession
    url = f"https://www.linkedin.com/jobs/search/?keywords={quote(query)}&location={quote(location)}"
    deadline = time.time() + minutes * 60
    with StealthySession(headless=False, user_data_dir=profile, timeout=120000) as session:
        r = session.fetch(url)
        page = session.context.pages[-1]
        if "authwall" in (page.url or "") or "/login" in (page.url or "") or "/challenges" in (page.url or ""):
            print("linkedin : connexion nécessaire — la page est ouverte, complétez-la", file=sys.stderr)
            while time.time() < deadline and "/jobs/search" not in page.url:
                page.goto(url)
                time.sleep(10)
            if "/jobs/search" not in page.url:
                print("linkedin : connexion non terminée dans le délai", file=sys.stderr)
                return []
            r = session.fetch(url)
        return linkedin_rows(r)


def indeed(query, location):
    """Indeed se lit dans le navigateur rendu ; le client sans navigateur reçoit 403."""
    url = f"https://fr.indeed.com/jobs?q={query}&l={location}&limit=50"
    r = StealthyFetcher.fetch(
        url,
        timeout=120000,
        headless=True,
        network_idle=True,
        extra_flags=["--disable-blink-features=AutomationControlled"],
    )
    if r.status != 200:
        print(f"indeed: {r.status}", file=sys.stderr)
        return []
    rows = []
    for card in r.css("div.cl-compact-job-card, div[data-bob='job-titled-brand-snippet'], div.jobSummary"):
        links = [a.attrib.get("href") for a in card.css("a")]
        texts = [clean(t.text) for t in card.css("::text") if t.text.strip()]
        if not texts:
            continue
        job_url = next((h for h in links if "viewjob" in h), None)
        if not job_url:
            continue
        rows.append({
            "title": texts[0],
            "company": texts[1] if len(texts) > 1 else "",
            "location": location,
            "url": "https://fr.indeed.com" + job_url if job_url.startswith("/") else job_url,
            "description": " ".join(texts[2:])[:2000],
            "source": "indeed",
        })
    return rows


def wttj_session(query, profile, minutes=10):
    """Session avec profil persistant : la connexion est gardée d'une campagne à l'autre.

    Si la page de résultats renvoie la page de connexion, la fenêtre est ouverte
    (headless=False) et on attend que l'utilisateur termine la connexion.
    """
    from scrapling.fetchers import StealthySession
    signin = "https://www.welcometothejungle.com/fr/authenticate/signin?redirect=%2Ffr%2Fjobs"
    url = f"https://www.welcometothejungle.com/fr/jobs?query={query}&page=1"
    deadline = time.time() + minutes * 60
    with StealthySession(headless=False, user_data_dir=profile, timeout=120000) as session:
        r = session.fetch(url)
        page = session.context.pages[-1]
        if "authenticate/signin" in (page.url or ""):
            print("wttj : connexion nécessaire — la page est ouverte, complétez-la", file=sys.stderr)
            while time.time() < deadline and "jobs?query" not in page.url:
                page.goto(url)
                time.sleep(10)
            if "jobs?query" not in page.url:
                print("wttj : connexion non terminée dans le délai", file=sys.stderr)
                return []
            r = session.fetch(url)
        return wttj_rows(r)


def wttj(query, cookies=None):
    """Welcome to the Jungle renvoie la page de connexion sans session de candidat."""
    url = f"https://www.welcometothejungle.com/fr/jobs?query={query}&page=1"
    r = StealthyFetcher.fetch(url, timeout=120000, headless=True, network_idle=True, cookies=cookies)
    if r.status != 200:
        print(f"wttj: {r.status}", file=sys.stderr)
        return []
    if "/authenticate/signin" in r.text:
        print("wttj: la page demande une connexion -> https://www.welcometothejungle.com/fr/authenticate/signin", file=sys.stderr)
        return []
    return wttj_rows(r)


def wttj_rows(r):
    rows = []
    for card in r.css("article, [data-testid*='job']"):
        links = [a.attrib.get("href") for a in card.css("a")]
        texts = [clean(t.text) for t in card.css("::text") if t.text.strip()]
        if not texts:
            continue
        job_url = next((h for h in links if "/fr/companies/" in h), None)
        if not job_url:
            continue
        rows.append({
            "title": texts[0],
            "company": texts[1] if len(texts) > 1 else "",
            "location": location_of(texts),
            "url": "https://www.welcometothejungle.com" + job_url if job_url.startswith("/") else job_url,
            "description": " ".join(texts[2:])[:2000],
            "source": "wttj",
        })
    return rows


def location_of(texts):
    known = ["Paris", "Île-de-France", "Lyon", "Bordeaux", "Toulouse", "Lille", "Nantes", "Remote", "Télétravail"]
    for t in texts:
        for k in known:
            if k.lower() in t.lower():
                return t
    return ""


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--site", required=True, choices=["linkedin", "indeed", "wttj"])
    ap.add_argument("--query", default="react développeur")
    ap.add_argument("--location", default="Paris, France")
    ap.add_argument("--pages", type=int, default=1)
    ap.add_argument("--cookies", help="fichier JSON de cookies (nom -> valeur) pour wttj")
    ap.add_argument("--profile", help="dossier de profil du navigateur pour garder la session (wttj, linkedin)")
    ap.add_argument("--minutes", type=int, default=10, help="délai pour terminer une connexion")
    ap.add_argument("--full", action="store_true", help="compléter la description depuis la page d'offre")
    ap.add_argument("--out", default="offres.json")
    a = ap.parse_args()

    if a.site == "linkedin" and a.profile:
        rows = linkedin_session(a.query, a.location, a.profile, a.minutes)
    elif a.site == "linkedin":
        rows = linkedin(a.query, a.location, a.pages)
        if a.full:
            for r in rows:
                d = linkedin_description(r["url"])
                if d:
                    r["description"] = d
                time.sleep(1.5)
    elif a.site == "indeed":
        rows = indeed(a.query, a.location)
    elif a.profile:
        rows = wttj_session(a.query, a.profile, a.minutes)
    else:
        rows = wttj(a.query, json.load(open(a.cookies, encoding="utf-8")) if a.cookies else None)

    json.dump(rows, open(a.out, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    print(f"{a.site}: {len(rows)} offre(s) -> {a.out}")


if __name__ == "__main__":
    main()
