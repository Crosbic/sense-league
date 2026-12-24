![Sense League: DualSense haptics for Rocket League](assets/banner.png)

# Sense League — DualSense haptics mod for Rocket League on PC

**Feel Rocket League on a PS5 DualSense controller on PC.** Haptic feedback in the controller body, adaptive triggers and the lightbar react to what happens in the match: ball hits, goals, saves, demolitions, boost, supersonic speed, jumps and landings.

Sense League is a small Windows tray app for the PS5 DualSense controller. It is **not a BakkesMod plugin and not an injected mod**: it runs outside the game, reads the official [Rocket League Stats API](https://www.rocketleague.com/en/developer/stats-api) and never touches the game process, its memory or its files. It was developed and tested in online ranked matches with Easy Anti-Cheat running.

[Русская версия](README.ru.md) · [Download the latest release](https://github.com/Crosbic/sense-league/releases/latest) · [Install](#install-and-first-run) · [FAQ](#faq)

## Features

- **Haptic feedback for match events.** Ball hit (stronger shots feel stronger), crossbar, save, demolishing an opponent, getting demolished, goals for and against, kickoff countdown and round start, win and loss, jump, double jump, landing.
- **Continuous effects.** A steady hum while boost is burning and a light tremble at supersonic speed.
- **Adaptive triggers.** Vibration or a kick in the trigger on hits and demolitions, vibration while boosting. The effect moves to L2 by itself when you drive in reverse.
- **Lightbar.** Your team colour, flashes on goals and on the match result.
- **Settings window.** For every event: on/off, one of 15 feedback patterns, strength, trigger mode and strength, and a "Test" button that plays the effect without the game. Master strength, weak-hit threshold and jump button are configurable too. Changes apply immediately. The window follows the Windows light or dark theme, transparency and accent colour; the last two can be turned off.
- **Starts and stops with the game.** The app sleeps in the tray while Rocket League is closed and wakes up when the game starts. Optional autostart with Windows.
- **Updates itself.** Once a day the app asks GitHub if there is a new version and shows it in the window and the tray. It installs nothing until you press "Update". The check can be turned off.

The app is available in English and Russian. It starts in your Windows language; you can pick another one in the settings (gear → General → Language). To add a language, copy [src/lang/en.rs](src/lang/en.rs), translate it and list it in [src/lang.rs](src/lang.rs).

## Requirements

- Windows 10 or 11.
- Rocket League with the Stats API enabled (see step 1 below). Tested with the Steam version.
- A DualSense connected in one of two ways:
  - **USB cable, directly.** No extra software is needed: body haptics, triggers and lightbar all work without DSX.
  - **Bluetooth through [DSX](https://dualsensex.com/) with DSX+**, in Virtual DualSense mode. Without DSX+ there are no haptics over Bluetooth.

  Both ways were tested on a real controller.

  Plain Bluetooth without DSX does not work: Windows gets no haptics audio channels from the controller that way. The settings window tells you when it sees the controller on Bluetooth only.
- DualSense Edge is recognised but untested.

## Install and first run

1. Close the game. Open `Documents\My Games\Rocket League\TAGame\Config\TAStatsAPI.ini` and in the `[TAGame.MatchStatsExporter_TA]` section set `PacketSendRate=60`. Leave the ports as they are: `Port=49123`, `WebPort=49124`. The game reads this file only at startup. If you do not have the file, see the [official Stats API page](https://www.rocketleague.com/en/developer/stats-api).
2. Download the exe from [releases](https://github.com/Crosbic/sense-league/releases/latest) and run it. There is no installer. The file is not signed, so Windows SmartScreen may warn you: "More info" → "Run anyway".
3. The settings window opens and an icon appears in the tray: grey means waiting for the game, blue means working, orange means the game is running but the controller was not found. Use the "Test" buttons to feel the effects without the game.
4. Start Rocket League. Haptics turn on by themselves. To launch the app with Windows, enable the autostart switch in the settings or in the tray menu.

**Updating.** From version 1.3 on, press "Update" in the settings window or in the tray menu. The app downloads the new version from this page's releases, checks its SHA-256, replaces its own file and restarts. Your settings and autostart are kept.

From 1.2 or older, update by hand once: exit the old version from its tray icon, run the new exe and, if you use autostart, turn it on again.

## How it works

```
Rocket League ── Stats API (WebSocket, 127.0.0.1:49124) ──▶ Sense League ──▶ DualSense
                                                            ├─ audio, channels 3–4 ─▶ body haptics
                                                            └─ HID output report ───▶ triggers, lightbar
```

- **Game data.** The game publishes match events and your car state through its official Stats API on a local WebSocket. The app is a client of that socket and has no other connection to the game.
- **Body haptics.** The DualSense voice-coil actuators are driven by sound: the app plays short waveforms into channels 3 and 4 of the controller's audio device. Game sound is not affected.
- **Triggers and lightbar.** Sent as a regular DualSense HID output report.
- **Jumps.** The Stats API does not report jumps, so they come from the jump button on the controller itself.
- **Settings.** A native Windows window drawn with Direct2D, with no browser inside. The app opens no ports.
- **Network.** The app talks to the Stats API on the same PC and to GitHub for updates: once a day it reads the latest release, and it downloads the exe only when you press "Update". It sends nothing about you or your matches. Turn off "Check for updates" and it only contacts GitHub when you press "Check now".

## Limitations

- Only what the Stats API exposes can be felt. Bumps between cars, the driving surface and the engine cannot be felt.
- The Stats API has to be enabled by hand in the ini file.
- Over a direct USB cable the game's own vibration and the haptics share the same actuators. They did not get in each other's way in our tests, but if effects cut out or feel like plain rumble, turn off Controller Vibration in the game settings.
- When you plug the controller in by cable, Windows may switch sound output to its speaker. Switch it back in the sound menu: haptics keep working, because the app finds the controller's audio device by itself.
- Tested on one PC with the Steam version, by USB cable and by Bluetooth through DSX. Reports from other setups are welcome in [issues](https://github.com/Crosbic/sense-league/issues).

## FAQ

**Is this a BakkesMod plugin?** No. BakkesMod is not needed, and nothing is loaded into the game.

**Does it work in online matches with Easy Anti-Cheat?** Yes, it was developed and tested in ranked matches with Easy Anti-Cheat running. The app only reads the Stats API and talks to the controller. It is still an unofficial project, so nobody can give you a guarantee on behalf of Psyonix or Epic Games.

**Does it work with the Epic Games version?** Not tested. If you try it, please share the result in [issues](https://github.com/Crosbic/sense-league/issues).

**Do I need DSX?** Only for Bluetooth, and there you need DSX+ as well. With a USB cable everything works without it.

**Does it work with DualShock 4, Xbox or other controllers?** No, only DualSense, and DualSense Edge is untested.

**Does it work on PS5?** No, it is a Windows app.

**I feel nothing. What should I check?** Press a "Test" button in the settings window.
- The test works but the game does not: check `PacketSendRate=60` in the ini file and restart the game.
- The test does not work either: check that the controller is connected by USB cable or through DSX in Virtual DualSense mode. Over Bluetooth, also check that you have DSX+.

## Where data is stored

- Settings: `%APPDATA%\rl-dualsense-haptics\config.json`. If a `config.json` lies next to the exe, that one is used instead.

To uninstall: turn autostart off, choose exit in the tray menu, delete the exe and the folder above. Versions 1.0 and 1.1 also left the `%LOCALAPPDATA%\rl-dualsense-haptics` folder; it is no longer used and can be deleted.

## Build from source

Needs Rust with the MSVC toolchain.

```bash
cargo build --release
```

The result is a single file, `target/release/rl-dualsense-haptics.exe`.

## License

Copyright © 2026 Crosbic.

Sense League is free software: you can redistribute it and modify it under the terms of the [GNU General Public License](LICENSE) version 3 or (at your option) any later version published by the Free Software Foundation.

The program is distributed in the hope that it will be useful, but **without any warranty**, including the warranty of fitness for a particular purpose. See the [license text](LICENSE) for details.

Whoever distributes the program or a modified version of it must publish the source code under the same license. The source code of each release is the commit its tag points to (`v1.0` and so on).

## Disclaimer

This is an unofficial fan project. It is not affiliated with or endorsed by Psyonix, Epic Games or Sony Interactive Entertainment. Rocket League, DualSense and PlayStation are trademarks of their respective owners.
