import { expect, test } from "bun:test";
import { createIdentityRuntime } from "../runtime";
import { phoneTestEnv } from "./support/phone-env";

interface ResponseBody {
  methods: { kind: string; channels: string[] }[];
  challenge: string;
  channel: string;
  nextResendAt: number;
  delivery: string;
  state: string;
  alternatives: string[];
}
const destination = "+2250712345678";
const origin = phoneTestEnv.BETTER_AUTH_URL;
const cases = [
  { methods: ["whatsapp"], sms: false, whatsapp: true },
  { methods: ["sms"], sms: true, whatsapp: false },
  { methods: ["whatsapp", "sms"], sms: true, whatsapp: true },
  { methods: [], sms: false, whatsapp: false },
];

for (const config of cases) {
  test(`OTP discovery, submission and fallback via HTTP with ${config.methods.join(" and ") || "no phone methods"}`, async () => {
    const sends: { channel: string; destination: string; code: string }[] = [];
    let now = Date.now();
    const env = {
      ...phoneTestEnv,
      AUTH_TERMS_MODE: "off" as const,
      PHONE_AUTH_MODE: config.whatsapp ? "whatsapp_first" as const : config.sms ? "sms_only" as const : "disabled" as const,
      OTP_SMS_ENABLED: config.sms,
      SMS_ROUTES: config.sms ? phoneTestEnv.SMS_ROUTES : [],
      AFRICAS_TALKING_USERNAME: config.sms ? "test" : undefined,
      AFRICAS_TALKING_API_KEY: config.sms ? "test" : undefined,
    };
    const runtime = await createIdentityRuntime(env, { now: () => now, delivery: {
      async send(message) {
        sends.push(message);
        return { status: config.methods.length === 2 && message.channel === "whatsapp" ? "uncertain" : "accepted" };
      },
    } });
    async function request(path: string, input?: object) {
      const response = await runtime.auth.handler(new Request(new URL(`/auth/edaya/${path}`, origin), input && {
        method: "POST",
        headers: { "content-type": "application/json", origin },
        body: JSON.stringify(input),
      }));
      return { status: response.status, body: await response.json() as ResponseBody };
    }
    try {
      const discovery = await request("methods");
      expect(discovery.body.methods.find(item => item.kind === "phone")).toMatchObject({ available: !!config.methods.length, channels: config.methods });
      const start = { kind: "phone", value: destination, requestId: crypto.randomUUID() };
      const initial = await request("otp/start", start);
      if (!config.methods.length) {
        expect(initial.status).toBeGreaterThanOrEqual(400);
        expect(sends).toHaveLength(0);
        return;
      }
      expect(initial.body.channel).toBe(config.methods[0]);
      expect(sends.map(send => send.destination)).toEqual([destination]);
      expect((await request("otp/start", start)).body.challenge).toBe(initial.body.challenge);
      expect(sends).toHaveLength(1);
      if (config.methods.length === 2) {
        expect(initial.body.delivery).toBe("uncertain");
        expect((await request("otp/status", { challenge: initial.body.challenge })).body.alternatives).toEqual(["sms"]);
        const fallback = { challenge: initial.body.challenge, action: "sms", requestId: crypto.randomUUID() };
        expect((await request("otp/resend", fallback)).status).toBe(429);
        expect(sends).toHaveLength(1);
        now = initial.body.nextResendAt + 1;
        const switched = await request("otp/resend", fallback);
        expect(switched.body.channel).toBe("sms");
        expect((await request("otp/resend", fallback)).body.challenge).toBe(switched.body.challenge);
        expect((await request("otp/verify", { challenge: switched.body.challenge, code: sends.at(-1)!.code })).body.state).toBe("complete");
        expect(sends.map(send => send.channel)).toEqual(["whatsapp", "sms"]);
      }
    }
    finally { await runtime.close(); }
  }, 30000);
}
