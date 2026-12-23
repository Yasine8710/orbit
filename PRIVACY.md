# Orbit privacy policy

Last updated December 19, 2026. Applies to Orbit for Windows (installer, portable and Microsoft Store) and Linux.

## The short version

Orbit has no account, no telemetry and no server of its own. The developer receives none of your data.

## Text you send to an AI provider

When you pick an action, chat, or ask for something by voice, Orbit sends that text to the AI provider you chose in Settings (for example OpenAI, Google Gemini, OpenRouter or your own OpenAI-compatible server), and only to it. Opening the menu sends nothing. Before the first send to a new provider address, Orbit asks you. That provider's own privacy policy then applies to what you send. With Ollama, the text stays on your PC.

Computer control (experimental, off by default) sends the task you gave, a description of the controls in the front window and, only when the model asks for it, a screenshot, to the provider you chose for it.

Read aloud with an online voice sends the text to be read to that voice's provider. Windows voices stay on your PC.

## What stays on your PC

- API keys, encrypted with Windows data protection (DPAPI) or your Linux keyring, and sent only to their own provider.
- Settings and your custom actions.
- History, which is off by default. When on, results are kept for 7 days and then deleted. You can clear it in Settings at any time.
- Screenshots and Screen text. The picture is never sent anywhere; only text you then run an action on goes to your provider.
- Microphone audio. The microphone is open only while you hold the voice keys, and audio is never recorded or stored.

Orbit's logs never contain your keys, your selected text, transcripts or screenshots.

## Update checks

The installer and Linux builds ask GitHub once a day whether a newer version exists. This request carries no personal data, and you can turn it off in Settings. The Microsoft Store version does not do this: the Store updates it.

## Children

Orbit does not knowingly collect data from anyone, including children.

## Changes and contact

Changes to this policy are published on this page with a new date. Questions: open an issue at [github.com/Yasine8710/orbit/issues](https://github.com/Yasine8710/orbit/issues).
