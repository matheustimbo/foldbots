# The app on your iPhone and iPad, through TestFlight

After each merge into `main` that changes the iOS app, and once the checks of that commit pass, a new build goes to
TestFlight by itself. You set this up once. From then on the TestFlight app on your devices offers the new version.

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
   of step 1 > **Download**. If Apple says that there are too many, stop: [there is another way](#there-is-no-room-for-a-certificate).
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

## By hand

GitHub > **Actions** > **TestFlight** > **Run workflow**, on `main`. It takes `main` as it is, also when its checks did not
pass. With **Send it to TestFlight** off, it builds and signs and stops there, which tries the certificate and the profile
but not the key. Such a try never stops a build that is to be sent. Or `gh workflow run testflight.yml --ref main -f send=false`.

To stop the sending for a while: `gh variable set TESTFLIGHT --body off`. To go on: `--body on`.

## When a build does not arrive

Look at GitHub > **Actions** > **TestFlight**, the newest run.

| What you see | What it is |
|---|---|
| No run | The run **CI** of that commit is still going, or failed. TestFlight waits for it to pass |
| Green, with `Sign and send` skipped | Nothing new for the iOS app, or a newer merge took its place. The step `due` says which |
| `TestFlight is not set up` | The steps above are not done, or it is off |
| `iOS app` failed | The app did not build. It is not about Apple's account |
| `the certificate is not the one of the profile, has expired or was revoked` | [Renew](#each-year) |
| `Apple did not take the build`, with `401` or `NOT_AUTHORIZED` | The key was revoked, or its user left the team. Do step 6 again, then 7 |
| The same, with `403`, or an agreement | The Account Holder has an agreement to accept, in App Store Connect > **Business** |
| The same, and no app found | The app of step 5 is missing, or the user of step 6 does not see it |
| The same, with `SDK version` | Apple asks for a newer Xcode: a newer `runs-on` in `ios-build.yml` and `testflight.yml` |
| All green, and nothing on the device | Apple works on a build for some minutes, at times an hour. In App Store Connect > the app > **TestFlight** it says **Processing**. If it says **Missing Compliance** or **Invalid Binary**, Apple also wrote to you by e-mail |
| It is there, and not on the device | The group of step 5 has no automatic distribution, or the device has another Apple Account |

After you cured the reason, **Re-run failed jobs** in that run works for 7 days, which is how long GitHub keeps the built app.
Later, use **Run workflow**. Both are safe: each takes a new number, and neither puts an old app over a newer one. The logs are public, so they show
Apple's errors without the ids and names. To read them whole you need a Mac with the certificate, not GitHub.

### Each year

The certificate and the profile last a year. The run warns 30 days before. Do steps 1, 3, 4 and 7 again, with the same
`.p8` if you kept it, or a new key. Builds that are in TestFlight go on. Then revoke the old certificate of FoldBots, and
no other: its date tells it.

### If a secret got out

Revoke the key in the profile of the second account, and the certificate of FoldBots in Certificates. Neither touches
another app. Then steps 1, 3, 4, 6 and 7.

### There is no room for a certificate

Apple limits how many distribution certificates a team has. **Do not revoke one: it may be what another app is signed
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
| `.github/workflows/ios.yml` | A pull request that touches the iOS app builds it, with no secret |
| `.github/workflows/ios-build.yml` | That build: unsigned, on a Mac of GitHub. The same for TestFlight |
| `.github/workflows/testflight.yml` | After CI passed on `main`, or by hand: whether it is due, the build, the signing, the sending |
| `scripts/ci-areas.sh` | What the iOS app is made from: `ios=` |
| `scripts/testflight-due.sh` | Compares with the last commit that was really sent |
| `scripts/testflight-number.sh` | The build number: the day and the time in UTC, when it is signed |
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

The third is used:

1. The account has other apps, and Apple cannot keep a team key to one app. Only the key of a user has the apps of that user.
2. Cloud signing is given to Admin and Account Holder. Apple lets a user of a lower role have it, and does not say the same of
   a key; reports differ. An Admin key would also be able to add people and release apps.
3. The certificate alone sends nothing, and does not put an app on anybody's device: that takes a profile, and a key.
4. The certificate and the key are of FoldBots only, so taking them back stops nothing else.
5. It costs you one invitation, and a renewal each year.

### What Apple is told

- **Encryption**: `ITSAppUsesNonExemptEncryption` is false. The app encrypts its connection with standard TLS and nothing of its
  own; the login is in the system's Keychain. The TLS is **not** the system's: Dart brings BoringSSL inside Flutter. Apple then
  [asks for a document](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption)
  only for an app that is on the App Store in France, and this one is on no store. **Before it goes to the App Store in France,
  this has to be looked at again.** The answer to export rules is the owner's, not Apple's.
- **Privacy manifest**: the app needs none of its own. Its own Swift calls the Keychain only, which needs no reason, and it
  collects nothing. Flutter's engine calls two kinds of API that need one, and brings its manifest; the build fails without it.
- **Local network**: iOS asks "FoldBots would like to find devices on your local network" the first time the app connects to an
  address of the Wi-Fi it is on, or to a `.local` name, also by `https`. Through Tailscale it does not ask, for
  [a VPN is no local network](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy).
  Whoever says no can change it in Settings > Privacy & Security > Local Network. The first try may fail while the question is
  open. No other permission is asked for.
