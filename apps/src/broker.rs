use suyan_engine::*;
use suyan_core::*;
use std::{fs,collections::HashMap,time::{Instant,Duration},sync::{Arc,Mutex,mpsc}};
use async_channel::Sender;
pub enum Display {Show(Frame,Option<EmojiPanel>,Settings,Anchor),Hide,Quit}
struct Entry{session:Session,app:String,touched:Instant,reload_pending:Option<SessionUpdate>,pending_english:Option<bool>}
pub fn start(ui:Sender<Display>)->anyhow::Result<()>{
    let mut e=Engine::open()?;
    let modes=home().join("modes.json");
    let saved:HashMap<String,bool>=fs::read(&modes).ok().and_then(|b|serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut tracker=AppModeTracker::new(saved);
    let (tx,rx)=mpsc::sync_channel::<(Request,Option<WordIndex>,mpsc::SyncSender<ipc::Reply>)>(64);
    let loading=Arc::new(Mutex::new(()));
    for worker in 0..5 {
        let tx=tx.clone();
        let loading=loading.clone();
        std::thread::spawn(move||{
            let _=ipc::serve_channel(move |r|{
                let wait=ipc::broker_timeout(&r.action);
                let (reply,recv)=mpsc::sync_channel(1);
                // Only one pipe worker can build an index; leave the others free for keys.
                let _guard;
                let words = if matches!(r.action, Action::Reload) {
                    _guard = loading.try_lock().ok()?;
                    Some(WordIndex::load().ok()?)
                } else { None };
                tx.try_send((r,words,reply)).ok()?;
                recv.recv_timeout(wait).ok()
            }, worker == 4);
        });
    }
    drop(tx);
    let mut sessions:HashMap<u64,Entry>=HashMap::new();
    let mut pool=vec![e.session(false)?];let mut shown=0;
    let mut dirty=false;
    let mut last_maint=Instant::now();
    loop{
        let idle_wait = next_idle_wait(
            dirty || emoji_history_dirty() || mixed_learning_dirty(),
            &sessions,
            shown,
        );
        let (r,words,reply)=match idle_wait {
            None => match rx.recv() {
                Ok(pair)=>pair,
                Err(_)=>anyhow::bail!("Pipe closed"),
            },
            Some(dur) => match rx.recv_timeout(dur) {
                Ok(pair)=>pair,
                Err(mpsc::RecvTimeoutError::Disconnected)=>anyhow::bail!("Pipe closed"),
                Err(mpsc::RecvTimeoutError::Timeout)=>{
                    flush_emoji_history();
                    flush_mixed_learning();
                    if dirty {persist(tracker.saved());dirty=false;}
                    sessions.retain(|i,s|*i==shown||s.touched.elapsed()<Duration::from_secs(600));
                    last_maint=Instant::now();
                    continue
                }
            },
        };
        let maintain=last_maint.elapsed()>=Duration::from_secs(30);
        if maintain {
            sessions.retain(|i,s|*i==shown||s.touched.elapsed()<Duration::from_secs(600));
            if dirty {persist(tracker.saved());dirty=false;}
            last_maint=Instant::now();
        }
        let mut f=Frame{eaten:true,..Default::default()};
        let id=r.session;
        let pid=(id>>32) as u32;
        match r.action {
            Action::Ping=>{}
            Action::Shutdown=>{persist(tracker.saved());let _=reply.send(Ok(f));break;}
            Action::Reload | Action::ReloadSettings => {
                f.eaten = reload(&mut e, &mut sessions, &mut pool, words).is_ok();
                if f.eaten {
                    if tracker.on_settings_reloaded(&e.settings) {
                        dirty = true;
                    }
                    for (&sid, entry) in &mut sessions {
                        let desired = tracker.desired_english_after_reload(
                            &entry.app,
                            entry.session.is_english(),
                            &e.settings,
                        );
                        if entry.session.frame.preedit.is_empty() {
                            if let Some(eng) = desired {
                                entry.session.set_english(eng);
                                tracker.sync_active_english((sid >> 32) as u32, &entry.app, eng);
                            }
                            entry.pending_english = None;
                        } else {
                            entry.pending_english = desired;
                        }
                    }
                }
            }
            Action::Focus(app) => {
                let english = tracker.on_focus(pid, &app, false, &e.settings);
                f.english=english;
                let mut session=if let Some(cached)=pool.pop(){cached}else{e.session(false)?};
                session.reset(english);session.set_app_context(&app);sessions.insert(id,Entry{session,app,touched:Instant::now(),reload_pending:None,pending_english:None});
                if shown!=0&&shown!=id{let _=ui.try_send(Display::Hide);shown=0;}
            }
            Action::FocusControl(app) => {
                let english = tracker.on_focus(pid, &app, true, &e.settings);
                f.english=english;
                let mut session=if let Some(cached)=pool.pop(){cached}else{e.session(false)?};
                session.reset(english);session.set_app_context(&app);sessions.insert(id,Entry{session,app,touched:Instant::now(),reload_pending:None,pending_english:None});
                if shown!=0&&shown!=id{let _=ui.try_send(Display::Hide);shown=0;}
            }
            Action::Blur|Action::BlurControl|Action::Hide=>{
                if shown==id{shown=0;let _=ui.try_send(Display::Hide);}
                if matches!(r.action,Action::Blur|Action::BlurControl) {
                    let within_app = matches!(r.action, Action::BlurControl);
                    tracker.on_blur(pid, within_app);
                    if let Some(mut entry)=sessions.remove(&id) && entry.reload_pending.is_none() && pool.len()<6{
                        entry.session.reset(false);entry.session.set_app_context("");pool.push(entry.session);
                    }
                }
            }
            Action::Input(k)=>{
                let Some(entry) = sessions.get_mut(&id) else {
                    // Only this branch can promise the key did not reach Rime.
                    let _ = reply.send(Err(ipc::ReplyError::UnknownSession));
                    continue;
                };
                // Never replace a live preedit. Switch before the first key of the next one.
                if entry.session.frame.preedit.is_empty() {
                    if let Some(update) = entry.reload_pending.take() {
                        update.apply(&mut entry.session);
                    }
                    if let Some(eng) = entry.pending_english.take() {
                        entry.session.set_english(eng);
                        tracker.sync_active_english(pid, &entry.app, eng);
                    }
                }
                entry.touched=Instant::now();
                let switch=matches!(k,Key::Shift);
                crate::perf::mark("input",r.serial);
                f=entry.session.input(k);
                crate::perf::mark("engine",r.serial);
                entry.session.frame.serial=r.serial;
                if shown==id && f.choices.is_empty() && !f.emoji {shown=0;let _=ui.try_send(Display::Hide);}
                if switch {
                    entry.pending_english = None;
                    if tracker.on_manual_shift(pid, &entry.app, f.english, &e.settings) {
                        dirty=true;
                    }
                } else if f.preedit.is_empty() && let Some(eng) = entry.pending_english.take() {
                    entry.session.set_english(eng);
                    f.english = eng;
                    tracker.sync_active_english(pid, &entry.app, eng);
                }
            }
            Action::Show(a)=>{
                let Some(entry)=sessions.get(&id) else{continue};
                if !entry.session.frame.choices.is_empty() || entry.session.frame.emoji {
                    shown=id;
                    crate::perf::mark("queue",entry.session.frame.serial);
                    let _=ui.try_send(Display::Show(entry.session.frame.clone(),entry.session.emoji_panel(),e.settings.clone(),a));
                }
            }
        }
        f.serial=r.serial;
        let _=reply.send(Ok(f));
        if maintain {
            flush_emoji_history();
            flush_mixed_learning();
        }
    }
    flush_emoji_history();
    flush_mixed_learning();
    let _=ui.try_send(Display::Quit);
    Ok(())
}
fn reload(
    engine: &mut Engine,
    sessions: &mut HashMap<u64, Entry>,
    pool: &mut Vec<Session>,
    words: Option<WordIndex>,
) -> anyhow::Result<()> {
    let next = engine.reconfigured(Settings::load(), words);
    if next.changes_sessions(engine) {
        // Stage any native schema changes before publishing anything. Missing schemas
        // must not shut down the input service or leave half the sessions updated.
        if sessions.is_empty() && pool.is_empty() {
            pool.push(next.session(false)?);
        }
        let mut updates = Vec::new();
        for entry in sessions.values_mut() {
            let update = next.prepare_update(&entry.session)?;
            updates.push((entry, update));
        }
        let pooled = pool.iter().map(|s| next.prepare_update(s)).collect::<anyhow::Result<Vec<_>>>()?;
        for (session, update) in pool.iter_mut().zip(pooled) {
            update.apply(session);
        }
        for (entry, update) in updates {
            if entry.session.frame.preedit.is_empty() {
                update.apply(&mut entry.session);
                entry.reload_pending = None;
            } else {
                entry.reload_pending = Some(update);
            }
        }
    }
    *engine = next;
    configure_emoji_history(engine.settings.emoji_history);
    reload_mixed_learning(engine.settings.mixed_learning);
    Ok(())
}
fn next_idle_wait(has_dirty: bool, sessions: &HashMap<u64, Entry>, shown: u64) -> Option<Duration> {
    if has_dirty {
        return Some(Duration::from_secs(2));
    }
    let mut earliest: Option<Duration> = None;
    for (id, entry) in sessions {
        if *id == shown {
            continue;
        }
        let rem = Duration::from_secs(600).saturating_sub(entry.touched.elapsed());
        earliest = Some(match earliest {
            Some(prev) => prev.min(rem),
            None => rem,
        });
    }
    earliest.map(|d| d.max(Duration::from_millis(100)))
}
fn persist(map:&HashMap<String,bool>){
    let temp=home().join("modes.tmp");
    if let Ok(b)=serde_json::to_vec(map) && fs::write(&temp,b).is_ok(){let _=fs::rename(temp,home().join("modes.json"));}
}

