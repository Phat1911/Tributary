# Race Updates: the video track plan (Winter Challenge, to 19 January 2027)

The plan for the Superteam Vietnam "Build Station: Winter Challenge | Race Updates" bounty.
Source of the rules: https://superteam.fun/earn/listing/build-station-winter-challenge-race-updates/ (read 2026-12-10).
Written 2026-12-11 at the founder's request. The director owns this file; the founder follows it.

## The rules that shape every video

- At most 2 minutes each. Vietnamese or English. Subtitles required. Any aspect ratio. On camera is optional.
- Real work on screen: a demo, a screen recording, code, a prototype. Unfinished work and failed experiments count, if the lesson is said.
- Prompts: what inspired you · where you got stuck · what helped · what changed, and what another builder can learn.
- Judged: evidence of progress 30 · useful learning 30 · honest reflection 20 · clear communication 10 · participation (several STVN sessions, and what was learned or applied there) up to 10.
- More uploads earn nothing by themselves. Views and likes do not count. One strong video can win.
- Allowed: AI-assisted editing, subtitles, translation. Not allowed: copied stories, fabricated progress.
- To enter: post publicly on X (caption, tag @SuperteamVN and @solana, hashtags #WinterChallenge #RaceUpdates); ONE Earn entry; all videos in one Google Drive folder, "anyone with the link can view", linked in the entry's "Anything Else" (the founder's information, 2026-12-11), with the X links and dates, the takeaways, the sessions attended with dates, and team credit.
- Dates: deadline 19 January 2027, 23:59 Vietnam time. Winners by 22 January, announced by 26 January. Keep every link accessible until then.

## The standard every video meets

- The founder's own voice, reading the script (English or Vietnamese). Synthesized voice is for hackathon demos, not for this track.
- Only real screens: the product, the tests, the chain, the founder's own screenshots of the sessions.
- Captions burned in, checked word for word against the script by the director before the founder watches.
- Each video names one lesson another builder can apply, and states the honest state (customers, collaborators, keys).
- Evidence kept under `target/video/raceN/` (screenshots, recordings, the script, the built file).

## The pipeline (per video)

1. The director writes the script (eight lines or fewer, about 105 seconds spoken) and the shot list.
2. The founder records the lines, one file per line, into `target/video/raceN/`.
3. The video agent assembles: trims, captions, exact frames; the director verifies captions, frames and audio.
4. The founder watches once, posts on X with the caption, adds the file to the Drive folder, updates the Earn entry.

## The Drive folder

Name: `Tributary · Winter Challenge · Race Updates`. Share: anyone with the link can view.
Files: `00 · Read me.txt`, then `01 · …mp4`, `02 · …mp4` in order. The read-me holds the project name, the repository, the one-sentence pitch, the list of videos with dates, and the sessions attended.

## The videos

| # | Working title | The lesson | Real screens | Target | Status |
|---|---|---|---|---|---|
| 01 | Where I got stuck: the supplier counted its own tokens | Write the sentence before the code; the model that writes never audits; test against the live service, with the date | The attack test failing on the fixed program; the 38-sentence suite; the on-chain InvalidProof refusal; the M16 suite as it stood | done | Posted 2026-12-11; corrected cut (line 7 re-recorded) to swap in |
| 02 | What three workshops changed in my project | Working is where the audit starts; the key lives with the user; not every problem needs a chain | The founder's screenshots of the three sessions, his questions visible; the D50 commit; the diagram slide; the M16 suite green on main | after 16 January 2027 (the founder's choice, 2026-12-12) | Scripted (the runbook, 2026-12-11); the founder records the lines after Demo Day; a reminder is set for 16 January, 18:00 |
| 03 | The audit of the count: what the auditor found | Only if the audit finds something; the lesson is the finding and the fix | The PoC, the row in AUDIT.md, the fix green | 2026-12-22 | Conditional on Session M16-C |
| 04 | The buyer's own key pays: building the wallet door | Payment, chain, then spendable: an order of operations is a sentence before it is code | The fifteen-sentence suite of M10 red, then green; a wallet signing a real prepayment on devnet | 2027-01-04 | Waits for M10 |
| 05 | Trying to make the first trade between strangers | Honest either way: what was asked, who said no, who said yes, what it cost | The asks, the chat excerpts with consent, the transaction if it happens | 2027-01-12 | Waits for the asks |
| 06 | Forty days building alone with AI models | The method: sentences first, separate models writing and auditing, live tests, a comment budget | The repository's own history: the sentences, the audit rows, the merges | 2027-01-16 | Scripted in January |

## The calendar

- 11 to 14 December: swap video 01 for the corrected cut; create the Drive folder and the read-me; update the Earn entry with the sessions (6, 8 and 10 December: to be confirmed from the posts). Video 02 is recorded after Demo Day (the founder's choice, 2026-12-12): on 16 January at 18:00 a reminder fires; assembly on the 17th.
- 15 December: the Long Tail form closes: replace the demo link with v9 if the founder prefers it.
- 16 to 22 December: the audit of the recount (M16-C), its fixes, video 03 if there is a finding. Long Tail results on 22 December.
- 23 December to 4 January: M10, the wallet-only door, in doctrine-suite mode; video 04.
- 5 to 12 January: the asks for the first trade and two multisig members; video 05.
- 13 to 16 January: Demo Day on the 16th; video 06.
- 16 January (evening): video 02 recorded; the director gives the final record plan: what exists, what is missing, the last recordings.
- 18 to 19 January: the last cut; the Drive folder complete and ordered; the Earn entry final; submitted before 23:59 on the 19th.

## Capture as you go (so no video lacks its evidence)

- Every STVN session: a screenshot with your name and your question, and the date. Put each in the entry.
- Before and after of each feature: the failing test, then the passing one.
- Every receipt: the transaction link, the page as shown.
- Failures and refusals, kept: they are the "where I got stuck" material.
- The asks and their answers, with consent before anything private is shown.

## Sessions attended so far

- 6 December 2026 (to confirm): "Build & Ship a Full-Stack Solana dApp in MetaScript".
- 8 December 2026 (to confirm): "Ship a Full-Stack dApp in 60 Minutes (Mobile-First)". Asked: what makes a Solana mobile dApp different.
- 10 December 2026 (to confirm): the panel "Not every problem needs a blockchain". Asked: are there web3 intern or junior jobs today; can AI credit move on-chain like gold.
