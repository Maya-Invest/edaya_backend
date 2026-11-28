import { CloudflareOtpEmail, createCloudflareEmailTransport } from "@edaya/adaptor-cloudflare-email";
import type { OtpEmailPort } from "@edaya/account";
import type { CloudflareEmailBinding, Environment } from "./env";
import { createLocalEmailBinding } from "./local-email";
import type { NotificationLocale } from "@edaya/notification-templates";
import { authOtpEmailCopy, teacherCodeEmailSubject, verificationLinkEmailCopy } from "@edaya/notification-templates";

/** Better Auth emails carry no language today; callers may pass one once the account preference exists. */
const AUTH_EMAIL_LOCALE: NotificationLocale = "en";

export type AuthOtpType = "sign-in" | "email-verification" | "forget-password" | "change-email";
export interface AuthOtpDeliveryInput {
  email: string;
  otp: string;
  type: AuthOtpType;
}
export interface AuthVerificationEmailInput {
  email: string;
  url: string;
  displayName?: string;
}
interface AuthEmailLogger {
  info: (obj: object, msg?: string) => void;
  warn: (obj: object, msg?: string) => void;
  error: (obj: object, msg?: string) => void;
}
function escapeHtml(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll("\"", "&quot;");
}
function otpCodeHtml(code: string): string {
  return `<p><strong style="font-size:24px;letter-spacing:4px;">${escapeHtml(code)}</strong></p>`;
}
function formatOtpEmail(input: {
  otp: string;
  type: AuthOtpType;
  locale?: NotificationLocale;
}): {
  subject: string;
  html: string;
  text: string;
} {
  const codeHtml = otpCodeHtml(input.otp);
  const copy = authOtpEmailCopy(input.type, input.locale ?? AUTH_EMAIL_LOCALE);
  if (!copy.intro)
    return { subject: copy.subject, html: codeHtml, text: input.otp };
  return {
    subject: copy.subject,
    html: `<p>${escapeHtml(copy.intro)}</p>${codeHtml}${copy.outro ? `<p>${escapeHtml(copy.outro)}</p>` : ""}`,
    text: `${copy.intro}\n\n${input.otp}${copy.outro ? `\n\n${copy.outro}` : ""}`,
  };
}
function formatVerificationLinkEmail(input: {
  url: string;
  displayName?: string;
  locale?: NotificationLocale;
}): {
  subject: string;
  html: string;
  text: string;
} {
  const locale = input.locale ?? AUTH_EMAIL_LOCALE;
  const safeUrl = escapeHtml(input.url);
  const copy = verificationLinkEmailCopy(locale, input.displayName);
  const htmlGreeting = input.displayName?.trim() ? verificationLinkEmailCopy(locale, escapeHtml(input.displayName.trim())).greeting : undefined;
  const greetingHtml = htmlGreeting ? `<p>${htmlGreeting}</p>` : "";
  const greetingText = copy.greeting ? `${copy.greeting}\n\n` : "";
  return {
    subject: copy.subject,
    html: `${greetingHtml}<p>${escapeHtml(copy.intro)}</p><p><a href="${safeUrl}">${escapeHtml(copy.cta)}</a></p><p>${escapeHtml(copy.copyLink)}</p><p>${safeUrl}</p>`,
    text: `${greetingText}${copy.intro}\n\n${copy.cta}: ${input.url}`,
  };
}
function parseFromAddress(value: string): {
  email: string;
  name?: string;
} {
  const match = value.match(/^([^<]*)<([^>]+)>$/);
  if (!match) {
    return { email: value.trim() };
  }
  const name = match[1]?.trim();
  const email = match[2]?.trim() ?? value.trim();
  return name ? { email, name } : { email };
}
function shouldLogAuthEmailInDev(env: Environment): boolean {
  return env.NODE_ENV === "development";
}
async function sendCloudflareEmail(env: Environment, binding: CloudflareEmailBinding, to: string, copy: {
  subject: string;
  html: string;
  text: string;
}): Promise<void> {
  const from = parseFromAddress(env.EMAIL_FROM);
  await binding.send({
    to,
    from: from.name ? { email: from.email, name: from.name } : from.email,
    subject: copy.subject,
    html: copy.html,
    text: copy.text,
  });
}
export function createAuthEmailSenders(env: Environment, log: AuthEmailLogger, options: {
  /** Only the dedicated testing server opts into delivery while NODE_ENV=test. */
  allowTestDelivery?: boolean;
  send?: (url: string, init: RequestInit) => Promise<Response>;
} = {}) {
  const suppressed = env.NODE_ENV === "test" && !options.allowTestDelivery;
  const binding = suppressed
    ? undefined
    : (env.EMAIL_TRANSPORT === "cloudflare" && env.EMAIL)
      || createLocalEmailBinding(env, message => log.warn({}, message), options.send);
  async function sendAuthVerificationOtp(input: AuthOtpDeliveryInput): Promise<void> {
    const normalizedEmail = input.email.trim().toLowerCase();
    const copy = formatOtpEmail(input);
    if (suppressed) {
      return;
    }
    if (binding) {
      await sendCloudflareEmail(env, binding, normalizedEmail, copy);
      if (shouldLogAuthEmailInDev(env)) {
        log.info({ email: normalizedEmail, type: input.type, delivery: "cloudflare" }, "Auth OTP sent");
      }
      return;
    }
    if (env.NODE_ENV === "production") {
      throw new Error("Auth OTP email delivery is not configured for production");
    }
    log.info({ email: normalizedEmail, type: input.type, delivery: "log" }, "Auth delivery omitted locally; use bun repo dev for captured OTP access");
  }
  async function sendAuthVerificationEmail(input: AuthVerificationEmailInput): Promise<void> {
    const normalizedEmail = input.email.trim().toLowerCase();
    const copy = formatVerificationLinkEmail(input);
    if (suppressed) {
      return;
    }
    if (binding) {
      await sendCloudflareEmail(env, binding, normalizedEmail, copy);
      if (shouldLogAuthEmailInDev(env)) {
        log.info({ email: normalizedEmail, delivery: "cloudflare" }, "Auth verification email sent");
      }
      return;
    }
    if (env.NODE_ENV === "production") {
      log.warn({ email: normalizedEmail }, "Auth verification email delivery is not configured for production");
      return;
    }
    log.info({ email: normalizedEmail, delivery: "log" }, "Auth verification email (set EMAIL_TRANSPORT=cloudflare for real email delivery)");
  }
  return {
    otpEmail: binding
      ? new CloudflareOtpEmail(createCloudflareEmailTransport(binding), parseFromAddress(env.EMAIL_FROM))
      : { async sendOtpEmail() {
        if (!suppressed && env.NODE_ENV === "production")
          return { status: "rejected", reason: "EMAIL_UNAVAILABLE", retryable: false };
        return { status: "accepted" };
      } } satisfies OtpEmailPort,
    canDeliverEmail: !!binding,
    async sendTeacherCode(to: string, message: string) {
      if (!binding)
        throw new Error("Email unavailable");
      await sendCloudflareEmail(env, binding, to, { subject: teacherCodeEmailSubject(), html: `<p>${escapeHtml(message)}</p>`, text: message });
    },
    sendAuthVerificationOtp,
    sendAuthVerificationEmail,
  };
}
