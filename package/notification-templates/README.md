# notification-templates

The single home of EDaya message wording, in French and English. It has no runtime dependencies, so Identity, School services and delivery adapters can all import it.

| File | Contents |
| --- | --- |
| `src/keys.ts` | School event keys, the invitation key and each key's named variables. |
| `src/school-events.ts` | Inbox, push, email and SMS wording for the 13 configurable school events. |
| `src/invitation.ts` | Invitation copy and the call-to-action text the email and SMS adapters append. |
| `src/identity.ts` | OTP codes, Better Auth emails and teacher quick sign-in codes. |
| `src/internal.ts` | Conversation and teacher-correction alerts (inbox and push only). |
| `src/labels.ts` | Platform labels and locale-aware date and time formatting. |
| `src/render.ts` | `{{variable}}` substitution, HTML escaping and SMS segment counting. |
| `src/locale.ts` | Supported locales and the bilingual helper for messages still sent in both languages. |

Adapters keep channel formatting only (HTML layout, buttons, SMS joining). They take every word from here. School-entered names are passed in as variables and are never translated.

`tests/catalog.test.ts` checks that every message has both languages, uses only declared variables, and stays within `SMS_SEGMENT_BUDGET`.
