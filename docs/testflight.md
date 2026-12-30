# The app on your iPhone, iPad and Mac, through TestFlight

After each merge into `main` that changes the iOS app or the Mac app, and once the checks of that commit pass, a new build
of that app goes to TestFlight by itself. You set this up once, first for iOS and then [for the Mac](#the-mac). From then on
the TestFlight app on your devices offers the new version. The two go apart: when one fails, the other still goes.

- Only people of your own Apple team can test it (internal testing), so Apple reviews nothing and nothing is waited for.
- A build works for 90 days. A newer one replaces it.
- Until you do the steps below, a merge sends nothing, and nothing fails.

## What you do once

You need: the Apple Developer account that the app will belong to, as Account Holder or Admin; a computer with this
repository, `openssl`, `python3` and [gh](https://cli.github.com) signed in as the owner of the repository; and a second
Apple Account of yours that is not in the team (step 6 says why).

**The account has other apps? Take away and replace nothing there.** Everything below is new and of FoldBots alone.

0. In App Store Connect, **Users and Access** > [**Integrations**](https://appstoreconnect.apple.com/access/integrations/api).
   If the page shows **Request Access**, the Account Holder has to press it and accept the terms. Apple looks at each request,
   and that can take days: do it first. Without it step 6 gives no key. If the page shows keys, or a button to generate one,
   there is nothing to do.
1. On the computer: `scripts/testflight-setup.sh begin`. It puts a file to give to Apple, `FoldBots.certSigningRequest`, in
   your Downloads. The key that belongs to it stays on the computer, so step 7 has to run there too.
2. In [Identifiers](https://developer.apple.com/account/resources/identifiers/list): **+** > **App IDs** > **App**. Description
   `FoldBots`, Bundle ID **Explicit**, `dev.foldbots.app`. Turn on no capability. **Register**. If it is in the list
   already, go on. If Apple says that it is not available, another account has it: see [below](#the-name-devfoldbotsapp-is-taken).
3. In [Certificates](https://developer.apple.com/account/resources/certificates/list): **+** > **Apple Distribution** > the file
   of step 1 > **Download**. If Apple says that there are too many, choose **iOS Distribution (App Store Connect and Ad Hoc)**
   there instead, with the same file: Apple counts that kind apart, and everything here takes it. If that one has no room
   either, stop: [there is another way](#there-is-no-room-for-a-certificate).
4. In [Profiles](https://developer.apple.com/account/resources/profiles/list): **+** > under Distribution, **App Store Connect** >
   the App ID `dev.foldbots.app` > the certificate of step 3 (the newest date) > a name, `FoldBots TestFlight` > **Download**.
5. In [App Store Connect](https://appstoreconnect.apple.com/apps): **+** > **New App**. iOS, name `FoldBots`, Portuguese (Brazil),
   bundle ID `dev.foldbots.app`, SKU `foldbots`, **Limited Access** with nobody marked. If the name is taken, any other does:
   the devices show FoldBots all the same. Then, in the app, **TestFlight** > **+** beside Internal Testing > a name,
   **Enable automatic distribution** on > **Create**. In the group: **Invite Testers** > mark yourself > **Add**.
6. In [Users and Access](https://appstoreconnect.apple.com/access/users): **+**, with the e-mail of your second Apple Account. Role
   **Developer** and no other. Under Apps, **FoldBots** alone. Leave out access to certificates, and leave **Generate
   Individual API Keys** on. Open the invitation in a private window and accept it as that account. There: your name, at the
   top right > **Edit Profile** > **Individual API Key** > **Generate Key** > **Download**. Apple gives it one time.
7. Put the three files alone in a new folder: `….cer`, `….mobileprovision` and `ApiKey_….p8`. Then
   `scripts/testflight-setup.sh finish <that folder>`. It checks that they belong together, makes the place in GitHub that
   only `main` may use, and puts them there. It shows no secret. Then send the first build with the command that it prints.
8. On the iPhone and the iPad: install [TestFlight](https://apps.apple.com/app/testflight/id899247664), signed in with your
   **own** Apple Account, the one of step 5. If a FoldBots of another team is on the device (`tool/iphone_trial.sh` put it
   there), delete it first: iOS does not put one over the other. You then need a new link to come in.

## The Mac

After the steps above. The key that GitHub has already sends the Mac app too, so no `.p8` is asked for. Nothing of the iOS
app changes.

1. `scripts/testflight-setup.sh begin`, on the computer where step 5 will run. One request does for both certificates.
2. In [Certificates](https://developer.apple.com/account/resources/certificates/list), two times **+** with the file of step 1:
   **Mac App Distribution**, which signs the app, and **Mac Installer Distribution**, which signs the package that it goes in.
   **Download** both.
3. In [Profiles](https://developer.apple.com/account/resources/profiles/list): **+** > under Distribution, **Mac App Store
   Connect** > the App ID `dev.foldbots.app` > the certificate Mac App Distribution of step 2 > a name,
   `FoldBots Mac TestFlight` > **Download**.
4. In [App Store Connect](https://appstoreconnect.apple.com/apps) > FoldBots: **Add Platform** > **macOS**. The group of the iOS
   app serves both.
5. Put the three files alone in a new folder: the two `.cer` and the `.provisionprofile`. Then
   `scripts/testflight-setup.sh finish-mac <that folder>`, and send the first build with the command that it prints.
6. On the Mac, with macOS 12 or newer: install [TestFlight](https://apps.apple.com/app/testflight/id899247664), signed in with
   the same Apple Account as on the iPhone. A FoldBots that `tool/mac_trial.sh` put in `~/Applications` is another app with the
   same name, with a login of its own: delete it when you no longer want it, after `foldbots-mac off` if it updates itself. The first time, the app needs a new link to come in.

## By hand

GitHub > **Actions** > **TestFlight** > **Run workflow**, on `main`. Choose the app, or **both**. It takes `main` as it is, also
when its checks did not pass. With **Send it to TestFlight** off, it builds and signs and stops there, which tries the certificate and the profile
but not the key. Such a try never stops a build that is to be sent. Or
`gh workflow run testflight.yml --ref main -f app=mac -f send=false`.

To stop the sending for a while: `gh variable set TESTFLIGHT --body off`, and `TESTFLIGHT_MAC` for the Mac. To go on:
`--body on`.

## When a build does not arrive

Look at GitHub > **Actions** > **TestFlight**, the newest run.

| What you see | What it is |
|---|---|
| No run | The run **CI** of that commit is still going, or failed. TestFlight waits for it to pass |
| Green, with `Sign and send the … app` skipped | Nothing new for that app, or a newer merge took its place. The step `due` says which |
| `TestFlight is not set up for this app` | The steps above are not done for it, or it is off |
| `iOS app` or `Mac app` failed | The app did not build. It is not about Apple's account |
| `the certificate is not the one of the profile, has expired or was revoked`, or the same of the installer | [Renew](#each-year) |
| `the package was not signed`, or `Sign` ran out of time | The Mac did not find the certificate of the installer, or asked for a password on a screen that nobody sees. It is for the scripts to cure, not for you |
| `Apple did not take the build`, with `401` or `NOT_AUTHORIZED` | The key was revoked, or its user left the team. Do step 6 again, then 7 |
| The same, with `403`, or an agreement | The Account Holder has an agreement to accept, in App Store Connect > **Business** |
| The same, and no app found | The app of step 5 is missing, or the user of step 6 does not see it |
| The same, with `SDK version` | Apple asks for a newer Xcode: a newer `runs-on` in `apple-build.yml` and `testflight.yml` |
| The same, for the Mac, with `platform` | Step 4 of [the Mac](#the-mac) is missing |
| All green, and nothing on the device | Apple works on a build for some minutes, at times an hour. In App Store Connect > the app > **TestFlight** it says **Processing**. If it says **Missing Compliance** or **Invalid Binary**, Apple also wrote to you by e-mail |
| It is there, and not on the device | The group of step 5 has no automatic distribution, or the device has another Apple Account |

After you cured the reason, **Re-run failed jobs** in that run works for 7 days, which is how long GitHub keeps the built app.
Later, use **Run workflow**. Both are safe: each takes a new number, and neither puts an old app over a newer one. The logs are public, so they show
Apple's errors without the ids and names. To read them whole you need a Mac with the certificate, not GitHub.

### Each year

The certificates and the profiles last a year. The run warns 30 days before. **Send a new build before you revoke
anything**: Apple says that a build which was sent and never reviewed, as all of these are, [may become Invalid
Binary](https://developer.apple.com/support/certificates/) when its certificate is revoked. Do one app after the other, each
from `begin` to its end: `finish` and `finish-mac` take away the key of the request that they used.

- **iOS**: steps 1, 3, 4 and 7 again, with the same `.p8` if you kept it, or a new key. Run the workflow by hand, and wait
  until the new build is on a device. Then revoke the old certificate, or leave it to expire.
- **Mac**: the same with steps 1, 2, 3 and 5 of [the Mac](#the-mac), and its two certificates.
- **When there is no room** for the new one beside the old (Apple says that there are too many), the old one has to go first.
  Revoke it, make the new one right after, of the same kind, do the other steps, and run the workflow by hand. Until that build
  arrives, the testers may lose the one that they have, and a merge builds the app and fails to sign it.

**Which certificate is the old one of FoldBots**: before you make a new profile, open the old one under
[Profiles](https://developer.apple.com/account/resources/profiles/list) > **Edit**. The one certificate that is marked there is
it. The date alone does not tell: another app may have one of the same day. The certificate of the Mac's installer is in no
profile. It is the only Mac Installer Distribution, or the one that expires with the Mac App Distribution. If two could be
it, revoke neither, and let it expire. The others are of other apps.

### If a secret got out

Revoke the key: in the profile of the second account, or for a key of the team under Users and Access > **Integrations**. Then
revoke the certificate of FoldBots in Certificates ([which one](#each-year)). Here nothing waits for a new build: the testers
may lose the one that they have. No certificate of another app is touched, but whatever sends another app with the same key of
the team needs a new one too. Then steps 1, 3, 4, 6 and 7, and for the Mac 1, 2, 3 and 5 of its own.

### There is no room for a certificate

Apple limits how many distribution certificates a team has, for each kind apart. This is for when neither Apple Distribution
nor iOS Distribution has room (step 3). **Do not revoke one: it may be what another app is signed
with.** Use one that is there: on the Mac that has it, Keychain Access > My Certificates > Apple Distribution > **Export**, as
`.p12` with a password. Choose it in step 4, and in step 7 put the `.p12` in the folder in place of the `.cer`. The script asks
for the password. The cost: if it gets out of here, revoking it stops the other app's builds too.

### The name dev.foldbots.app is taken

`tool/iphone_trial.sh` registers it by itself, in the team that the Mac names. If that is another team, delete the App ID
there (Identifiers > it > **Remove**) and do step 2 again. An ID that was once used in App Store Connect does not come free.

### Apple refuses the key of the second account

Then make a key of the team: Users and Access > **Integrations** > **Team Keys** > **+**, access **Developer**. Put the `AuthKey_….p8` in the
folder in place of the other. The script asks for the Issuer ID, which is on that page. Never give it Admin. It reaches every
app of the account, as the table below says, so prefer the other.

## How it is made

| Part | What it does |
|---|---|
| `.github/workflows/apple.yml` | A pull request that touches the iOS app or the Mac app builds it, with no secret. It also runs what needs a Mac and no build |
| `.github/workflows/apple-build.yml` | That build: unsigned, on a Mac of GitHub. The same for TestFlight |
| `.github/workflows/testflight.yml` | After CI passed on `main`, or by hand: whether it is due, the build, the signing, the sending. For each app apart |
| `apps/app/tool/store_build.sh` | The build itself, of `ios` or `mac` |
| `scripts/ci-areas.sh` | What each app is made from: `ios=` and `mac=` |
| `scripts/testflight-due.sh` | Compares with the last commit of that app that was really sent |
| `scripts/testflight-number.sh` | The build number: the day and the time in UTC, when it is signed |
| `scripts/testflight-app.py` | What Apple would refuse in the built app, before it goes |
| `scripts/testflight-send.sh` | Signs, checks what came out, sends, and takes the secrets off the machine |
| `scripts/testflight-check.sh` | The cases of all that, on Linux: `mise run testflight-check` |
| `packages/foldies/tools/icon.mjs` | The icon, from a Foldie: `pnpm run icon` there |

The secrets are in the environment `testflight`, which only `main` may use. Whoever may write to `main` can use them, so keep
that to yourself. The build runs the code of every dependency and has no secret. The job that has them runs none of that code,
but it signs what the build made: a dependency that turns bad is in the app that you get, and does not have the keys.

### Which key, and why

What each can do if it gets out, by [Apple's table of roles](https://developer.apple.com/support/roles/) and
[its page on keys](https://developer.apple.com/documentation/appstoreconnectapi/creating-api-keys-for-app-store-connect-api):

| | Signs by | If it gets out | Asks of you |
|---|---|---|---|
| Team key, **Admin**, with cloud signing | Apple, with no certificate here | Everything in every app of the account: people, certificates, releases, taking an app away | One key |
| Team key, **Developer** | Certificate and profile | Builds and TestFlight of every app of the account. No release, no people, no new distribution certificate | A key, a certificate, a profile |
| **Key of a user, Developer, who sees FoldBots alone** | Certificate and profile | Builds and TestFlight of FoldBots | The same, and the invitation |

**Only the third keeps the damage to FoldBots.** With a key of the team, of either role, whoever gets it reaches every app of
the account. That holds for both apps here, for the iOS app and the Mac app go with the same key. The certificates are of
FoldBots alone in every case, but it is the key that sends.

The third is the one to prefer:

1. The account has other apps, and Apple cannot keep a team key to one app. Only the key of a user has the apps of that user.
2. Cloud signing is given to Admin and Account Holder. Apple lets a user of a lower role have it, and does not say the same of
   a key; reports differ. An Admin key would also be able to add people and release apps.
3. The certificate alone sends nothing, and does not put an app on anybody's device: that takes a profile, and a key.
4. The certificate and that key are of FoldBots only, so taking them back stops nothing else.
5. It costs you one invitation, and a renewal each year.

### The Mac app

- It is signed part by part: its libraries, then the app with the sandbox and the network of
  `apps/app/macos/Runner/Release.entitlements`, and with the two entitlements that the profile gives, which say what app it is
  and whose. Those give it [its place for the login](flutter-app.md), and TestFlight takes no app without them. Then the
  installer package around it, with a certificate of its own. The package is opened again, and all that is looked at there.
- Refused before the sending, for Apple would refuse it: no category, no icon in all sizes, a system older than macOS 12 (which
  has no TestFlight), one processor alone, a file that not everybody may read, a link that leads out, and any program that is
  not signed by us. The marks that a Mac puts on files from outside are taken away.
- The build numbers are of the same kind as for iOS. Apple counts each platform apart, and on a Mac a number may never go
  down, also in a new version.
- The symbols that make a report of a crash readable do not go with it. For iOS they do.

### What Apple is told

- **Encryption**: `ITSAppUsesNonExemptEncryption` is false. The app encrypts its connection with standard TLS and nothing of its
  own; the login is in the system's Keychain. The TLS is **not** the system's: Dart brings BoringSSL inside Flutter. Apple then
  [asks for a document](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption)
  only for an app that is on the App Store in France, and this one is on no store. **Before it goes to the App Store in France,
  this has to be looked at again.** The answer to export rules is the owner's, not Apple's.
- **Privacy manifest**: the app needs none of its own. Its own Swift calls the Keychain only, which needs no reason, and it
  collects nothing. Flutter's engine calls two kinds of API that need one, and brings its manifest; the build fails without it.
- **Category** (Mac): Productivity.
- **Local network**: iOS, and macOS from 15 on, ask "FoldBots would like to find devices on your local network" the first time the app connects to an
  address of the Wi-Fi it is on, or to a `.local` name, also by `https`. Through Tailscale it does not ask, for
  [a VPN is no local network](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy).
  Whoever says no can change it in Settings > Privacy & Security > Local Network (System Settings on a Mac). The first try may fail while the question is
  open. No other permission is asked for.
