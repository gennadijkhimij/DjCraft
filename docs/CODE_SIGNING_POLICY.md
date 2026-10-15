# Code signing policy / Політика підпису коду

**Status / Стан:** application to SignPath Foundation not yet submitted; releases are unsigned.
Заявку до SignPath Foundation ще не подано; випуски поки без підпису.

Free code signing provided by [SignPath.io](https://signpath.io), certificate by
[SignPath Foundation](https://signpath.org) — *once the application is approved.*

## What is signed / Що підписується

`djcraft.exe` and `djcraft-cli.exe` from the official releases of
<https://github.com/gennadijkhimij/DjCraft>, built by GitHub Actions (`.github/workflows/release.yml`)
from a tagged commit of this repository. Nothing built elsewhere is signed.

## Team roles / Ролі

| Role | Person |
|---|---|
| Committer, reviewer | Gennadij Khimij ([@gennadijkhimij](https://github.com/gennadijkhimij)) |
| Approver (approves each signing request) | Gennadij Khimij |

All accounts with commit or approval rights use two-factor authentication.

## Privacy / Приватність

DjCraft does not transfer any information to networked systems unless specifically requested by
the user. It has no telemetry and no automatic update check. The only network access is opening
a web link from a document in the browser, after the user confirms it.

DjCraft нічого не передає в мережу без прямої дії користувача: немає телеметрії й автоматичної
перевірки оновлень. Єдиний вихід у мережу — відкриття вебпосилання з документа в браузері після
підтвердження.

## Steps to enable / Як увімкнути

1. Repository public on GitHub, owner account with 2FA.
2. Apply at <https://signpath.org/apply> (open-source licence: MIT OR Apache-2.0).
3. In SignPath: project slug `DjCraft`, artifact configuration `windows-exe` (a zip with the two
   `.exe` files, Authenticode), signing policies `test-signing` and `release-signing`.
4. In GitHub → Settings → Secrets and variables → Actions: variable `SIGNPATH_ORGANIZATION_ID`,
   secret `SIGNPATH_API_TOKEN`. The release workflow then signs automatically.
5. Change **Status** above.
