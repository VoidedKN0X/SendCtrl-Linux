# Changelog

What changed in each release of SendCtrl for Linux, newest first. Every release on the [Releases page](https://github.com/VoidedKN0X/SendCtrl-Linux/releases) has the same notes, with the download and its SHA-256.

This file follows the release list in the app's AppStream metadata (`data/com.vknxworks.SendCtrl.metainfo.xml`), which is what GNOME Software shows.

## v1.0.24 (2027-01-01)

**Fixed**

- With the phone on its side and the keyboard open there is only a low strip left for the app. The field you type in now stays in sight there in more cases, also with very large text
- Settings at very large text: what is chosen stands below its name, so long words there are no longer broken into pieces
- The title of Settings keeps its whole word at very large text after the phone was turned upright
- A file of the app that is read at the very moment it is saved for the first time no longer counts as damaged
- A newer library for the connection with the phone's keyring, where the app keeps its keys

Tested on a PC with the phone's system and a made-up second device: it is found, made a favourite and renamed; a file shared by link, the history, Settings at very large text in French; 400 starts with and without a PIN. On a Fairphone 6: the update from 1.0.23 with a PIN, a wrong and the right PIN, five starts while locked. Not tried: another phone.

## v1.0.23 (2026-12-31)

**Fixed:** **A wrong port is no longer another port.** When you added a device by its address with a port that is no number, SendCtrl tried port 53317 without a word. Now a wrong address or port is marked in red and Add stays off until it's right. In the settings, a port or multicast address that can't be used is marked too.

After a window to save a file, the app could now and then close by itself; that is fixed. With the phone on its side and back upright, a large number no longer keeps the window too wide.

Tested on a PC with the phone's system and a second SendCtrl as the other device: a file and a text sent, a file and a text received, the files compared byte by byte; the PIN for receiving; a file fetched through the link page; a favourite added, renamed and kept; an entry of the history copied and deleted, the history cleared; the settings changed and looked at again after a restart; name and port saved to a file, changed and read back; 400 starts with and without a PIN. On a Fairphone 6: the update from 1.0.22 with a PIN, a wrong and the right PIN. Not tried: another app than SendCtrl on the other side with this version, and a real network.

## v1.0.22 (2026-12-30)

**"Forgot PIN?"** now asks this phone's keyring first. When the keyring was shut and its question was closed or not answered, the receive history was cleared and only then it turned out that the lock couldn't go. Now nothing is deleted until the keyring is open. (Seen on a PC with the phone's system.)

**Very large text:** the hints in empty fields get smaller letters instead of being cut off, and long words in the German and French texts break where they should.

**Screen readers:** the two fields for a PIN are read out with their name.

**German dates** are written with their dot ("29. Dez."), and one line in About ("Google-free, telemetry-free") that was in English in every language is translated.

Tested on a PC with the phone's system: 15 pages and small windows, light and dark, in normal and in very large text, in English, German and French, upright and on its side; the keyring shut, refused, and opened later, with and without a PIN, with the history there again, and with the newer keyring service oo7, new and moved over; the PIN page with a keyboard and by touch, "Forgot PIN?" refused and agreed to; 400 starts, half of them locked. On a Fairphone 6: the update from 1.0.21 with a PIN, a wrong and the right PIN, "Forgot PIN?" refused, five starts while locked. Not tried: sending to and from other devices in a real network, the phone's own password prompt and fingerprint reader.

## v1.0.21 (2026-12-30)

**The phone's keyring still shut** (for example after a start unlocked by finger): the history and "Recently received" say that they wait for the keyring, instead of staying empty or "Nothing received yet", and show themselves as soon as the keyring is open. You can type its password at leisure; SendCtrl receives nothing until then, as the Receive page says. What arrives while the keyring stays closed (its question answered with no) is kept and put in the history as soon as it opens. A PIN typed meanwhile waits for the answer and says that too, instead of failing after a few seconds.

**Very large text:** titles, buttons and the name of the page in the tab bar fit, and long words break less often.

Tested on a PC with the phone's system: 13 pages and small windows, light and dark, in normal and in very large text, in English, German and French, upright and on its side; the keyring shut, refused, and opened after 25 seconds, with and without a PIN, with the history there again; files and a message received from a second SendCtrl before and after that; the PIN page with a keyboard and by touch, "Forgot PIN?" refused and agreed to; 400 starts, half of them locked. On a Fairphone 6: the update from 1.0.20 with a PIN, a wrong and the right PIN, "Forgot PIN?" refused, five starts while locked. Not tried: sending to and from other devices in a real network, the phone's own password prompt and fingerprint reader.

## v1.0.20 (2026-12-30)

With the phone on its side, the page for your PIN goes back to its top after a wrong PIN, so you see "Wrong PIN" or how long to wait. Before, that text stayed out of sight when you had scrolled down to the lower digits. When you close the question for the phone's password after "Forgot PIN?", SendCtrl says that nothing was deleted and you can go on with your PIN. Checked on a Fairphone 6 with made-up data and a test build of the same code: updated from 1.0.19 with a PIN, a wrong PIN refused, "Forgot PIN?" refused, PIN changed, after a restart the old one is refused and the new one opens. On a PC with the phone's system: the lock page on its side at two text sizes with wrong PINs, the wait and the right PIN, "Forgot PIN?" in every way with a stand-in for the phone's password, and 100 starts with and without a PIN. Not tried: turning the phone itself, a real finger.

## v1.0.19 (2026-12-29)

**Better:** when you turn the phone while typing, or the keyboard opens, the field you type in stays in sight and you go on typing in it, also in questions such as "Add by address".

**Fixed:** in the largest text size, the page with the version and the request from a device that isn't verified fit the screen, and long buttons in questions show all their words. Long texts keep their right height after you turn the phone.

**Fixed:** when you close the keyring's own password window during "Forgot PIN?", it comes up again at your next try.

**Fixed:** the app PIN and the device's keys survive a change of the phone's keyring service (from gnome-keyring to oo7). Before, a PIN changed after such a switch could end up in the keyring twice. Found by testing on a PC. Also closed: in rare cases a check at the start could keep the app from opening (seen in another Ctrl app, not in this one).

Checked on a Fairphone 6 with a test build of the same code: update from 1.0.18 with a PIN, a wrong PIN refused, typing in "Add by address". The rest was checked on a PC with the phone's system; there, files and texts were also sent between two copies of SendCtrl, and the files arrived unchanged. Not tried: turning the phone itself, scrolling with a real finger, and sending between two real devices with this version.

## v1.0.18 (2026-12-27)

**Fixed:** When the app lock comes on while your PIN is being checked or while "Turn off app lock" is still at work, the lock now stays on and the PIN is asked again; before, the lock could go off anyway (found by reading the code). Unlocking with your fingerprint: the app asks for your finger on every lock while it is in front, stops asking when you leave it, and tries once more when another program has the reader. When you leave Settings while it asks for your finger to turn this on, it stays off. Before, the reader could stay busy after you left, so that nothing else could use it. When the app locks while you are changing your PIN and a finger opens it again, the current PIN is asked first once more; before, a new PIN could be set without it. The delete key of the PIN page has a name for screen readers. Short messages at the bottom are no longer broken inside a word, and long ones stay inside their frame. With very large text, pages are no longer wider than the screen: long words, buttons and rows go on a second line. Checked with a second copy of SendCtrl on a Fairphone 6 (a test build of the same code) and on a PC with the phone's system (the released build); the app lock coming on during a check was tried on the PC only, the fingerprint only with a stand-in reader, not with a real finger.

## v1.0.17 (2026-12-26)

**Fixed:** With a receive PIN and a keyring that doesn't answer, SendCtrl could stand still for up to 15 seconds. Now it stays usable, says why it isn't receiving yet and goes on by itself. SendCtrl also says so when a setting can't be saved, for example because the phone's storage is full; the receive PIN then stays as it was. Turning on fingerprint unlock asks for your PIN first. Tried on the phone with made-up data: a silent keyring, turning the receive PIN on and off with full storage, and the update from 1.0.16 with a PIN. A history entry that can't be saved was only checked by automatic tests, and the fingerprint part with a stand-in reader, not with a real finger.

## v1.0.16 (2026-12-25)

The keys of the PIN page stay in place while its text changes; at large text, taps could miss. Messages at large text get shorter lines, so none is cut off. New: short vibrations on tabs, switches and PIN keys, and a firmer one for a wrong PIN, in the same places as on Android. They follow the phone's own feedback setting. Fingerprint not tried.

## v1.0.15 (2026-12-25)

a settings, identity, history or app lock file that is there but can't be read is no longer treated as empty: it is kept under a dated name before anything is written, and SendCtrl tells you once. After damaged settings this phone is only visible while Receive is open, until you change that. The app lock stays on when its file is damaged: SendCtrl uses a second copy of it, or asks this phone's keyring and shows nothing until it answers. This phone's identity is never replaced by itself: when it can't be read, SendCtrl asks you first, and nothing is sent or received until then. When the keyring doesn't answer, turning the app lock off says so and the lock stays on. The window no longer waits for a keyring that doesn't answer, a fault found by reading the code of 1.0.14. Tried on a phone with made-up files: the update from 1.0.14 with a PIN, damaged settings, damaged lock files and a silent keyring. A damaged identity or history in this version was only checked by automatic tests.

## v1.0.14 (2026-12-24)

**Fixed:** the app lock now covers everything of SendCtrl, open dialogs included. After unlocking, what was open and typed is still there.

## v1.0.13 (2026-12-24)

The app PIN page shows a dot for every digit you type again, and a wrong PIN is shown in red. Turning the app lock on or off no longer jumps back to the top of Settings. A message you send is listed by its text instead of a random file name. The box to type a message has round corners, and the pages fit the screen in German with large text.

## v1.0.12 (2026-12-24)

After wrong PINs, the wait goes on while SendCtrl is closed, and a wait that is over no longer starts again when you open SendCtrl again.

## v1.0.11 (2026-12-24)

When the phone's keyring doesn't answer at the start, SendCtrl no longer makes a new identity for this phone (other devices then saw a stranger). It says that it can't receive yet and goes on by itself when the keyring answers. A PIN that couldn't be checked is no longer called wrong and isn't counted. New: save your settings to a file and restore them; report a bug, source code, licence and support in the app.

## v1.0.10 (2026-12-23)

Forgot PIN? now clears the receive history before the app lock goes off, and finishes a reset that was interrupted. The pages fit in French with large text, sizes use a comma in Dutch, French and German, and starting uses less processor time.

## v1.0.9 (2026-12-22)

Messages about a failed connection or a file that cannot be read or written no longer show the system's own text such as "Connection refused (os error 111)": they say what happened in plain words, in English, Dutch, French and German.

## v1.0.8 (2026-12-22)

**New:** The Receive tab offers once to set a receive PIN, and Settings > Receive has a new switch, Visible only while Receive is open: with it on, other devices can only find this phone and send to it while the Receive tab is on screen (a running transfer is never cut off). Opening SendCtrl now uses about a quarter of the processor time it did, long messages wrap, and tapping the open tab goes back to the top.

## v1.0.7 (2026-12-18)

The app lock is harder to get around: it stays on when its settings file is removed, the wait after wrong PINs survives a restart, the app locks when the phone's screen locks, and Forgot PIN asks for the phone's password first. Messages appear above the tab bar.

## v1.0.6 (2026-12-16)

Privacy and polish: data the app keeps (history, recents, saved forecasts and similar) is now encrypted at rest with a key in your keyring; GalleryCtrl no longer leaves thumbnails of vaulted or deleted photos behind; lower idle CPU in SkyCtrl; layout fixes found in the final review.

## v1.0.5 (2026-12-15)

The floating tab bar sits lower: 12 px above the bottom edge instead of higher up, with lists, mini player, buttons and toasts moved along.

## v1.0.4 (2026-12-15)

Discovery works again when SendCtrl starts before Wi-Fi is up or the network changes: it now notices new interfaces and announces itself again. Mobile-data interfaces are left out.

## v1.0.3 (2026-12-15)

Works when installed from the Ctrl apk repository (in /usr) as well as with install.sh.

## v1.0.2 (2026-12-15)

Full review: memory leaks fixed, lower idle battery use, smoother scrolling with the Android blur, text grows with the system text size, no keyboard popping up on page open, a "Run in the background" switch where the app can run in the background, translations and dates in your language, and many smaller look and stability fixes.

## v1.0.1 (2026-12-14)

Screens line up with the Android app: content and top bars 20 px from both edges, no doubled top bar padding.

## v1.0.0 (2026-12-14)

First release.
