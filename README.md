# Horizon

A lightweight live wallpaper for Windows 10 and 11. It draws your market, tasks and training as a landscape behind your desktop icons.

![Horizon by day](docs/day.png)

| In the picture | What it is | From |
|---|---|---|
| Front mountain | All Share Index, 30 days | StockPulse |
| Hills behind | Oil and gold, 30 days | StockPulse |
| Trees above and below the shore | Top 10 rising and falling | StockPulse |
| Lines on the right | World prices and the sectors they help or hurt | StockPulse |
| The sun and its path | The time, and today's tasks | Flow State |
| Campfires | Calories burned, today and each day this week | Flow State |
| Stars (evening) | Training days in a row | Flow State |
| Footprints and heart | Steps and average heart rate today, and steps each day this week (evening) | Flow State |

Market hours show from 06:00, evening from 18:00. You can fix either one from the tray icon, and it stays that way after a restart.

## Animals

Every 2 to 6 minutes, at random, some animals pass by for a few seconds. They stay behind the numbers and never cover them.

![A herd on the ridge](docs/animals.png)

| Who | When | What sets it |
|---|---|---|
| Birds | By day, more often in the morning and when the market is up | More birds when more shares rise |
| One deer | Any time, more often from 16:00 to 20:00, and when you finish a task | |
| A herd | The same, and when you finish the last task of the day | One deer for each day of your training streak, 3 to 6 |
| Reindeer | Any time, more often in December | |
| Fireflies | In the evening | More of them after more focus time |

To switch them off, click the sun icon and untick **Animals**. **Show some animals now** in the same menu calls them at once.

## Use it

1. Run `horizon.exe`. It starts with sample data.
2. Click the sun icon near the clock, then **Connect your apps...**, and give each app's address and key (below).
3. Turn on **Start with Windows** in the same menu.

To look at it in an ordinary window: `horizon.exe --window` (add `--day` or `--evening`, and `--animals` to see one group after the other).

### Keys

Make a different key for each app with `openssl rand -hex 32`.

- **StockPulse:** save it in Vercel as `WALLPAPER_TOKEN` and redeploy.
- **Flow State:** run `supabase/wallpaper_feed.sql`, then `select vault.create_secret('<key>', 'wallpaper_secret');` in the Supabase SQL editor.

## Light on the PC

- Draws once a minute, or when new numbers arrive. It draws on the processor and never uses the graphics card.
- Animals are drawn on the processor too, only where they are, about 30 times a second while they pass. In between they cost nothing. Measured on Windows at 1920x1080: about 3% of one processor core while they pass, and about 1 MB of memory. Windows itself may use the graphics card a little to show the movement. They come half as often on battery and not at all in battery saver.
- Does nothing while a game, a full screen app or a maximised window hides the desktop, or while the display is off: no drawing, no animals and no downloads.
- Asks for numbers every 2 minutes while the Colombo exchange is open (09:30 to 14:40 on the PC's clock), otherwise every 10. Half as often on battery, a quarter in battery saver. When it can't reach your apps, for example before Wi-Fi is ready, it tries again after 15 seconds, then less and less often.

## Security

- The keys can only read a small summary. The app never holds a database key or a password.
- Keys are kept in Windows Credential Manager, encrypted for your Windows account. Nothing is written to a file.
- Keys are sent only over HTTPS, only in a header, and only to the address you saved. Redirects are refused.
- To cut off a lost PC, replace the key in StockPulse and Flow State.

## Limits

- Main screen only; other screens keep their own wallpaper.
- `horizon.exe` isn't signed, so Windows SmartScreen warns the first time: **More info**, then **Run anyway**.

## Work on it

```
cargo test
cargo run --example picture -- 11 42 1920 1080 day.png   # draws the sample scene, on any system
cargo run --release --example animals -- herd 20 15 1920 1080 24 folder   # films a visit as PNGs
cargo build --release
```

`src/scene.rs` turns the data into a picture, `src/render.rs` draws it, `src/wildlife.rs` moves the animals, `src/feed.rs` downloads the numbers, and `src/win/` is the Windows part.
