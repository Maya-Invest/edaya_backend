//! Dispatch only validated work. Each local operation has one transaction.
use super::*;
use leases::Barrier;

impl Recipient {
    pub(super) async fn transaction(
        self,
        state: &State,
        operation: impl FnOnce(&Driver, Partition<'_, Driver>) -> domain::Result<Value> + 'static,
    ) -> domain::Result<Value> {
        edaya_sqlite_do::transaction(state, move |db| {
            operation(&db, Partition::open(&db, &self.0)?)
        })
        .await
    }

    pub(super) async fn local(
        self,
        state: &State,
        operation: impl FnOnce(&Driver, Partition<'_, Driver>) -> domain::Result<Value> + 'static,
    ) -> Result<Response> {
        reply(self.transaction(state, operation).await)
    }
}

impl Validated {
    pub(super) async fn run(self, state: &State, env: &Env) -> Result<Response> {
        let recipient = self.recipient;
        match self.command {
            Command::WakeBilling => {
                wake_before(state, 1).await?;
                Response::empty()
            }
            Command::Identity(action) => {
                identity::owner::run(state, env, recipient.0, action).await
            }
            Command::Prime(plan) => onboarding::install(state, env, recipient.0, plan).await,
            Command::AuthorizeThread { request, recover } => {
                conversation::authorize(
                    state,
                    env,
                    recipient.0,
                    serde_json::from_value(request)?,
                    recover,
                )
                .await
            }
            Command::Execute(raw) => {
                annual::execute(state, env, recipient.0, serde_json::from_value(raw)?, None).await
            }
            Command::ReserveSchedule {
                year,
                request,
                commit,
            } => timetable::reserve(state, env, recipient.0, year, *request, commit).await,
            Command::CommitTimetable(raw) => {
                let batch: timetable::Commit = serde_json::from_value(raw)?;
                annual::execute(
                    state,
                    env,
                    recipient.0,
                    batch.request,
                    Some((batch.revision, batch.sessions)),
                )
                .await
            }
            Command::Invalidate(ticket) => recipient.invalidate(state, ticket, false).await,
            Command::Drain(ticket) => recipient.invalidate(state, ticket, true).await,
            Command::Subscribe {
                target,
                scope,
                initial,
                versions,
            } => {
                recipient
                    .subscribe(state, env, target, scope, initial, versions)
                    .await
            }
            Command::Receive(event) => recipient.receive(state, env, event).await,
            Command::Candidates => {
                let Key::Account(subject) = &recipient.0 else {
                    return reply(Err(Error::Forbidden));
                };
                let lease = access::get(state, env, Key::Platform, "memberships").await?;
                let db = Driver(state.storage().sql());
                access::check(&db, &lease.ticket).map_err(|_| dispatch::unavailable())?;
                use edaya_platform::ports::tenants::Directory;
                reply(
                    domain::SubjectId::new(subject)
                        .and_then(|s| edaya_sqlite::platform::PlatformStore::new(db).candidates(&s))
                        .map(|v| json!(v)),
                )
            }

            Command::WhatsappReceipt(receipt) => {
                recipient
                    .emit(state, env, move |db, repo| {
                        repo.start_changes()?;
                        let changed =
                            edaya_school::services::notifications::dispatch::whatsapp_receipt(
                                &Store::open(db, &receipt.school)?,
                                &receipt.school,
                                &receipt.delivery,
                                &receipt.attempt,
                                domain::notifications::delivery::Receipt {
                                    status: receipt.status,
                                    destination: None,
                                    provider_message_id: receipt.id,
                                    occurred_at: Instant::from_timestamp(receipt.timestamp, 0)
                                        .ok_or(Error::Storage)?,
                                },
                            )?;
                        repo.publish_changes(now().timestamp_millis())?;
                        Ok(json!(changed))
                    })
                    .await
            }
            Command::Whatsapp(command) => {
                recipient
                    .local(state, move |_, repo| {
                        repo.whatsapp(command, now().timestamp())
                    })
                    .await
            }
            Command::Quota(attempt) => {
                let settings = env.clone();
                recipient
                    .local(state, move |_, repo| {
                        let Key::DeliveryLimiter(method, _) = repo.key else {
                            return Err(Error::Forbidden);
                        };
                        let (name, default) = match method.as_str() {
                            "email" => ("EDAYA_EMAIL_PER_SECOND", 10),
                            "whatsapp" => ("EDAYA_WHATSAPP_PER_SECOND", 10),
                            "push" => ("EDAYA_PUSH_PER_SECOND", 50),
                            _ => return Err(Error::Forbidden),
                        };

                        let rate = var(&settings, name)
                            .ok()
                            .and_then(|r| r.parse::<u32>().ok())
                            .unwrap_or(default);
                        Ok(json!(repo.slot(
                            &attempt,
                            now().timestamp_millis(),
                            rate
                        )?))
                    })
                    .await
            }
            Command::Manifest => {
                recipient
                    .local(state, |db, repo| {
                        Ok(json!(onboarding::manifest(db, repo.key)?))
                    })
                    .await
            }
            Command::FinishThread(ticket) => {
                recipient
                    .local(state, move |_, repo| {
                        repo.forget(&ticket)?;
                        Ok(Value::Null)
                    })
                    .await
            }
            Command::Messaging(raw) => {
                recipient
                    .local(state, move |db, repo| {
                        let operation: domain::notifications::messaging::Operation =
                            serde_json::from_value(raw).map_err(|_| Error::Storage)?;
                        let subject = operation.account.subject_id.clone();
                        if *repo.key != Key::Account(subject.as_str().into()) {
                            return Err(Error::Forbidden);
                        }
                        let account = edaya_sqlite::platform::PlatformStore::new(db);
                        let result = edaya_school::services::notifications::messaging::run(
                            account.messaging(),
                            &subject,
                            operation,
                            now(),
                        )?;
                        serde_json::to_value(result).map_err(|_| Error::Storage)
                    })
                    .await
            }
            Command::Preferences(raw) => {
                recipient
                    .local(state, move |db, repo| {
                        use edaya_school::ports::notifications::Messaging;
                        let account: domain::notifications::messaging::Account =
                            serde_json::from_value(raw).map_err(|_| Error::Storage)?;
                        if *repo.key != Key::Account(account.subject_id.as_str().into()) {
                            return Err(Error::Forbidden);
                        }
                        Ok(json!(
                            edaya_sqlite::platform::PlatformStore::new(db).preferences(&account)?
                        ))
                    })
                    .await
            }
            Command::Resolve(selector) => {
                #[cfg(feature = "local-fixtures")]
                let schools = env.var("EDAYA_FIXTURES").ok().map(|v| v.to_string());
                recipient
                    .local(state, move |db, repo| {
                        let Key::School(id) = repo.key else {
                            return Err(Error::Forbidden);
                        };
                        let id = SchoolId::new(id)?;
                        #[cfg(feature = "local-fixtures")]
                        school::initialize_fixture(db, &id, schools)?;
                        Store::open(db, &id)?;
                        Ok(json!(
                            selector
                                .resolve(db)?
                                .or(annual::Selector::Default.resolve(db)?)
                        ))
                    })
                    .await
            }
            Command::Publish {
                destination,
                stream,
                id,
                correlation,
                payload,
            } => {
                recipient
                    .emit(state, env, move |_, repo| {
                        let event = repo.enqueue(
                            &destination,
                            &stream,
                            &id,
                            &correlation,
                            &payload,
                            now().timestamp_millis(),
                        )?;
                        Ok(json!({"serial":event.serial}))
                    })
                    .await
            }
            Command::View {
                source,
                stream,
                resource,
            } => {
                recipient
                    .local(state, move |_, repo| {
                        Ok(json!(repo.view(&source, &stream, &resource)?))
                    })
                    .await
            }
            Command::Fence {
                scope,
                epoch,
                operation,
            } => {
                recipient
                    .barrier(state, scope, epoch, Barrier::Fence(operation))
                    .await
            }
            Command::Release {
                scope,
                epoch,
                operation,
            } => {
                recipient
                    .barrier(state, scope, epoch, Barrier::Release(operation))
                    .await
            }
            Command::Check { scope, epoch } => {
                recipient.barrier(state, scope, epoch, Barrier::Check).await
            }
        }
    }
}
