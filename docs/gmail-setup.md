# Setting up Gmail for the first test

For the owner, about 15 minutes. Google's pages change now and then, so a button may be named a little differently. If a page looks quite different or asks for something not listed here, stop and say so.

**Never put a password or one of the two codes into the chat with Claude.** They belong only on Google's pages and in EsyPilot's Settings.

## 1. The test account

1. Create a new Gmail account that is only for testing. Do not use your own.
2. Signed in with it, open <https://contacts.google.com> and add two contacts. Replace `name` with your test address before the @, so that everything comes back to you:

| Name | Email |
|---|---|
| Cecilia Moss | `name+cecilia1@gmail.com` |
| Cecilia Hart | `name+cecilia2@gmail.com` |

## 2. Register EsyPilot with Google

1. In a browser where **only the test account** is signed in (a private window is easiest), open [Google's page for personal use](https://console.cloud.google.com/auth/overview/personal?apis=ws,wsmcp,tasksmcp&clientType=desktop&isAgent=true).
2. Choose "Create a new project" and give it any name.
3. Check that "Desktop app" is chosen and that **"Use this client for an AI-powered agent" is ticked**. Google's rules ask for this.
4. Read Google's terms and accept them if you agree. That is yours to do.
5. Continue. Google shows two codes, a **Client ID** and a **Client secret**. Leave the page open: the secret is shown only once.

If Google asks for a payment card, stop. It should not be needed.

## 3. Connect EsyPilot

1. Start EsyPilot yourself in File Explorer: `D:\AI Projects\Tools\esypilot\target\release\esypilot.exe`. If it is already running, quit it first from its icon beside the clock, so that the new version starts.
2. Open Settings, go to "Email" and press **Connect Gmail**.
3. Paste both codes and press **Continue in your browser**.
4. Your browser opens Google's page. If it is signed in with another account, choose the test account. Tick everything EsyPilot asks for: sending emails, making drafts, seeing contacts.
5. EsyPilot should say "Connected as" with the test address.

If it does not:

| What you see | What to do |
|---|---|
| "a service is not switched on" | [Switch on Gmail's server for AI programs](https://console.cloud.google.com/flows/enableapi?apiid=gmailmcp.googleapis.com) and [Gmail and contacts](https://console.cloud.google.com/flows/enableapi?apiid=gmail.googleapis.com,people.googleapis.com) with the test account, wait a few minutes, then press "Try again" |
| "does not accept your registration for AI programs" | Tick "Use this client for an AI-powered agent" at Google, then press "Try again" |
| Google's page says a permission or "scope" is not valid | Stop and tell Claude. EsyPilot asks for less than Google's examples do, and this test shows whether that works |

## 4. The first contact

Open PowerShell from the Start menu and run:

```powershell
& "D:\AI Projects\Tools\esypilot\target\release\esypilot.exe" --gmail-check | Out-Host
```

It keeps two drafts, then asks whether it may send one email from the test account to itself. It refuses every other address. After that it asks you to add a contact called Quentin Moss and measures how long Google needs to find it. What it prints holds no address and no code, so it can be pasted into the chat.

Then look into the test mailbox and check three things:

1. Under which name does the email arrive?
2. Does the text look complete: two spaces before one line, a dot at the start of the next, the greetings in several languages, the smiley?
3. Does the attached text file open?

To compare the text letter for letter, open the email in Gmail, choose "Download message" in its menu with the three dots, and put the file into `D:\AI Projects\Tools\esypilot\runs`.

Once Gmail is connected, EsyPilot's panel can write emails too, and clicking Send there sends a real one to whoever the card shows. So connect only the test account.
