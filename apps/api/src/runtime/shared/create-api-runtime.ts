import { resolveFcmTransport } from "@edaya/adaptor-fcm";
import { methodEnabled } from "@/lib/sms-config";
import { schoolDeliveryAdapters, schoolPhoneAdapters, whatsAppClient } from "./adapters/school-delivery";
import { resolveSmsRouter } from "./adapters/sms-router";
import { createSystemActorMetadata } from "@edaya/authorization";
import { resolveInvitationDispatchRecipient, resolveNotificationDispatchRecipient } from "@edaya/service";
import { SchoolSchedulerSignals, transactionContext } from "@edaya/adaptor-postgres";
import type { PostgresTransactionalDb } from "@edaya/adaptor-postgres";
import {
  createNotifyRuntime,
  createNotifySqlFromDrizzle,
  createWhatsAppTemplateStatusLookup,
  drainPendingSchoolNotifications,
  recordSchoolPhoneReceipt,
  recordWhatsAppTemplateStatus,
  replaceWhatsAppTemplateCatalog,
  sendJob,
} from "@edaya/adaptor-notify";
import type { NotifyRuntime, NotifySql, NotifyWriter } from "@edaya/adaptor-notify";
import type { SmsTransportPort } from "@edaya/core";
import type { ApiSchoolApplication } from "@/lib/school-api/application";
import { composeIdentity } from "@/identity/composition";
import { applyInProcessNotifyDeliveryEvent } from "@/runtime/shared/adapters/notify-delivery-sink";
import { isNotifyConfigured } from "@/runtime/shared/adapters/notification-gateway";
import { resolveEmailTransport } from "@/runtime/shared/adapters/email-transport";
import { resolveSmsTransport } from "@/runtime/shared/adapters/sms-transport";
import { createAppLogger } from "@/runtime/shared/adapters/pino-logger";
import type { Environment } from "@/runtime/shared/env/schema";
import type { ApiRuntime, DatabaseHandle } from "@/runtime/types";
import type { IdentityClient } from "../../identity/server/index";

import { resolveWebappOrigin } from "@/runtime/shared/env/derived";
import { invitationSecurity } from "./invitation-security";

export interface InitSchoolApplicationExtras {
  identityClient: IdentityClient;
  notifyWriter?: NotifyWriter;
}

export interface CreateApiRuntimeOptions {
  env: Environment;
  identityClient?: IdentityClient;
  runBackground?: (work: () => Promise<void>) => Promise<void>;
  resolveSchoolHandle: () => Promise<DatabaseHandle>;
  initSchoolApplication: (
    db: PostgresTransactionalDb,
    extras: InitSchoolApplicationExtras,
  ) => Promise<ApiSchoolApplication>;
}

export function createNotificationDispatcher(
  env: Environment,
  school: ApiSchoolApplication,
  sql: NotifySql,
  sms: SmsTransportPort,
  log: (message: string, extra?: Record<string, unknown>) => void,
  phones = schoolPhoneAdapters(env, resolveSmsRouter(env)),
): NotifyRuntime {
  const disabled = {
    async send(): Promise<never> {
      throw new Error("method_unavailable");
    },
  };
  const email = methodEnabled(env, "business", "email") || methodEnabled(env, "invitation", "email") ? resolveEmailTransport(env, log) : disabled;
  const fcm = methodEnabled(env, "business", "push") ? resolveFcmTransport(env.FCM_SERVICE_ACCOUNT_JSON, log) : disabled;
  return createNotifyRuntime({
    openInvitationToken: invitationSecurity(env).open,
    webappOrigin: resolveWebappOrigin(env),
    sql,
    env,
    sms,
    log,
    email,
    fcm,
    adapters: schoolDeliveryAdapters(env, phones, email, fcm),
    resolveSchoolRecipient: (request) => {
      const actor = createSystemActorMetadata({ systemId: "notify-adapter", schoolId: request.schoolId, requestId: `notify:${request.deliveryId}`, reason: "Resolve current notification recipient" });
      return resolveNotificationDispatchRecipient(school.forActor(actor).baseService, request);
    },
    resolveInvitationRecipient: (request) => {
      const actor = createSystemActorMetadata({ systemId: "invitation-dispatch", schoolId: request.schoolId, requestId: `invitation:${request.invitationId}`, reason: "Resolve current invitation delivery" });
      return resolveInvitationDispatchRecipient(school.forActor(actor).baseService, request);
    },
    onDeliveryEvent: event => applyInProcessNotifyDeliveryEvent(school, event),
  });
}

/** Adapters built for previews only: formatting never reaches a transport. */
const previewOnlyTransport = {
  async send(): Promise<never> {
    throw new Error("preview_only");
  },
};

export async function createApiRuntime(options: CreateApiRuntimeOptions): Promise<ApiRuntime> {
  const smsRouter = resolveSmsRouter(options.env);
  let schoolApplicationPromise: Promise<ApiSchoolApplication> | undefined;
  let closing: Promise<void> | undefined;
  let resolvedSchoolHandle: DatabaseHandle | null = null;
  const notifySql = async () => createNotifySqlFromDrizzle((await getResolvedSchoolHandle()).db);
  const phones = schoolPhoneAdapters(options.env, smsRouter, createWhatsAppTemplateStatusLookup(notifySql));
  let dispatcher: NotifyRuntime | undefined;
  const logger = options.env.LOG_LEVEL === "silent" ? undefined : createAppLogger(options.env);
  const log = (message: string, extra?: Record<string, unknown>) => logger?.info(extra ?? {}, message);
  const notifyConfigured = isNotifyConfigured(options.env);
  let sms: SmsTransportPort | undefined;
  function getSmsTransport() {
    return sms ??= resolveSmsTransport(options.env, log, smsRouter);
  }

  async function getResolvedSchoolHandle(): Promise<DatabaseHandle> {
    resolvedSchoolHandle ??= await options.resolveSchoolHandle();
    return resolvedSchoolHandle;
  }

  async function getDispatcher() {
    if (!notifyConfigured)
      return undefined;
    const school = await getSchoolApplication();
    const handle = await getResolvedSchoolHandle();
    return dispatcher ??= createNotificationDispatcher(options.env, school, createNotifySqlFromDrizzle(handle.db), getSmsTransport(), log, phones);
  }

  const identity = composeIdentity(options.env, getSchoolApplication, {
    smsRouter,
    schoolReceipt: async receipt => recordSchoolPhoneReceipt(createNotifySqlFromDrizzle((await getResolvedSchoolHandle()).db), receipt),
    whatsappTemplateStatus: async update => recordWhatsAppTemplateStatus(await notifySql(), update),
  });
  const identityClient = options.identityClient ?? identity.client;

  function getSchoolApplication(): Promise<ApiSchoolApplication> {
    return schoolApplicationPromise ??= initializeSchoolApplication();
  }

  async function initializeSchoolApplication() {
    const { db } = await getResolvedSchoolHandle();
    const notifyWriter = notifyConfigured
      ? {
          sql: createNotifySqlFromDrizzle(db, () => transactionContext.getStore() ?? db),
          businessPhones: phones.businessPhone,
          invitationPhones: phones.invitationPhone,
          invitationEmailEnabled: methodEnabled(options.env, "invitation", "email"),
          sms: { implemented: getSmsTransport().implemented },
          // Previews and availability use the sending adapters; their transports are never called here.
          adapters: schoolDeliveryAdapters(options.env, phones, previewOnlyTransport, previewOnlyTransport),
        }
      : undefined;
    return options.initSchoolApplication(db as PostgresTransactionalDb, { identityClient, notifyWriter });
  }

  return {
    env: options.env,
    schoolOpened: () => !!resolvedSchoolHandle,
    async schedulerSignals() {
      await getSchoolApplication();
      return new SchoolSchedulerSignals((await getResolvedSchoolHandle()).db as ConstructorParameters<typeof SchoolSchedulerSignals>[0]);
    },
    async sendNotificationJob(id) {
      const notify = await getDispatcher();
      if (!notify)
        throw new Error("Notification runtime unavailable");
      await sendJob(id, notify);
    },
    async refreshWhatsAppTemplates() {
      const client = whatsAppClient(options.env);
      if (!client || !options.env.WHATSAPP_BUSINESS_ACCOUNT_ID)
        return;
      await replaceWhatsAppTemplateCatalog(await notifySql(), await client.listTemplates(options.env.WHATSAPP_BUSINESS_ACCOUNT_ID));
    },
    async drainNotifications() {
      if (!options.runBackground && options.env.PAUSE_JOBS)
        return;
      const drain = async () => {
        const runtime = await getDispatcher();
        if (runtime)
          await drainPendingSchoolNotifications(runtime);
      };
      if (options.runBackground)
        await options.runBackground(drain);
      else
        await drain();
    },
    getSchoolApplication,
    getIdentityRuntime: identity.resolve,
    getIdentityClient() {
      return identityClient;
    },
    close: () => closing ??= (async () => {
      const results = await Promise.allSettled([identity.close(), resolvedSchoolHandle?.dispose()]);
      const failures = results.filter(r => r.status === "rejected");
      if (failures.length)
        throw new AggregateError(failures.map(r => (r as PromiseRejectedResult).reason), "API cleanup failed");
    })(),
  };
}
