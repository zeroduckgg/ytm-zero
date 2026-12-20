use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use ytm_core::{AudioPlayer, Error, MusicSource, Collection, Kind, LyricLine, PlayerEvent, Queue, Repeat, StreamInfo, Track};

slint::include_modules!();

pub fn run(data_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    run_with(data_dir, |_| ())
}

/// `hook` memasang integrasi khusus platform; hasilnya hidup selama jendela.
pub fn run_with<T>(data_dir: &Path, hook: impl FnOnce(&App) -> T) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(data_dir)?;
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let source: Arc<dyn MusicSource> = Arc::new(ytm_source::RustyPipeSource::new(data_dir)?);
    let app = App::new()?;

    let weak = app.as_weak();
    let stop_after = Arc::new(AtomicBool::new(false));
    let stop_flag = stop_after.clone();
    let player = Arc::new(Mutex::new(ytm_player::PlayerHandle::spawn(move |event| {
        let flag = stop_flag.clone();
        ui(&weak, move |app| match event {
            PlayerEvent::Playing => {
                app.set_playing(true);
                app.set_status("".into());
            }
            PlayerEvent::Paused => app.set_playing(false),
            PlayerEvent::Track(id) => app.invoke_advanced(id.into()),
            PlayerEvent::Ended => {
                app.set_playing(false);
                // "Berhenti setelah lagu ini": jangan lanjut ke lagu berikutnya, sekali saja.
                if flag.swap(false, SeqCst) {
                    app.set_sleep("Tidur: mati".into());
                } else {
                    app.invoke_next(true);
                }
            }
            PlayerEvent::Position(s) => {
                app.set_position(s as f32);
                app.invoke_tick(s as i32);
                let passed = app.get_times().iter().filter(|t| (0..=s as i32).contains(t)).count();
                app.set_line(passed.saturating_sub(1) as i32);
            }
            PlayerEvent::Error(e) => {
                app.set_playing(false);
                app.set_status(friendly(&e).into());
            }
        });
    })));

    let state = Rc::new(RefCell::new(State {
        lib: ytm_db::open(&data_dir.join("library.db"))?,
        queue: Queue::default(),
        shown: Vec::new(),
        lists: Vec::new(),
        open: None,
        charts: Arc::default(),
        artist_tracks: Arc::default(),
        artist_albums: Arc::default(),
        home_recent: Vec::new(),
        home_fav: Vec::new(),
        home_thumbs: Vec::new(),
        home_lists: Vec::new(),
        radio_buf: Arc::default(),
        skips: Arc::default(),
        related: Arc::default(),
        resume_at: Cell::new(None),
        cols: Arc::default(),
        opened: Arc::default(),
        loaded: std::cell::Cell::new(false),
        dir: data_dir.join("unduhan"),
        job: None,
    }));
    let results: Arc<Mutex<Vec<Track>>> = Arc::default();
    let [typing, searching, loading]: [Arc<AtomicU64>; 3] = Default::default();
    let (src, weak, seq, handle) = (source.clone(), app.as_weak(), typing.clone(), rt.handle().clone());
    let history = state.clone();
    app.on_typed(move |text| {
        if text.trim().is_empty() {
            seq.fetch_add(1, SeqCst); // batalkan saran yang sedang dimuat
            if let Some(app) = weak.upgrade() {
                show_history(&app, &history.borrow().lib);
            }
            return;
        }
        if weak.upgrade().is_some_and(|a| a.get_offline()) {
            return;
        }
        let (src, weak, seq) = (src.clone(), weak.clone(), seq.clone());
        let id = seq.fetch_add(1, SeqCst) + 1;
        handle.spawn(async move {
            // Debounce: hanya ketikan terakhir yang dikirim.
            tokio::time::sleep(Duration::from_millis(300)).await;
            if seq.load(SeqCst) != id {
                return;
            }
            let list = if text.trim().len() < 2 {
                Vec::new()
            } else {
                src.suggestions(&text).await.unwrap_or_default()
            };
            if seq.load(SeqCst) == id {
                ui(&weak, move |app| {
                    let list: Vec<SharedString> = list.into_iter().take(5).map(Into::into).collect();
                    app.set_history_mode(false);
                    app.set_suggestions(ModelRc::new(VecModel::from(list)));
                });
            }
        });
    });

    let (src, weak, list, handle) = (source.clone(), app.as_weak(), results.clone(), rt.handle().clone());
    let local = state.clone();
    app.on_search(move |text| {
        typing.fetch_add(1, SeqCst);
        let id = searching.fetch_add(1, SeqCst) + 1;
        if looks_like_link(&text) {
            let buf = local.borrow().radio_buf.clone();
            if let Some(app) = weak.upgrade() {
                app.set_history_mode(false);
                app.set_suggestions(Default::default());
                app.set_status("Membuka tautan...".into());
            }
            let (src, weak) = (src.clone(), weak.clone());
            handle.spawn(async move {
                let found = src.resolve_link(&text).await;
                ui(&weak, move |app| match found {
                    Ok(list) if !list.is_empty() => {
                        if let Ok(mut b) = buf.lock() {
                            *b = list;
                        }
                        app.set_status("".into());
                        app.invoke_radio_ready(); // memutar daftar hasil tautan
                    }
                    Ok(_) => app.set_status("Tautan itu tidak berisi lagu.".into()),
                    Err(e) => app.set_status(friendly(&e.to_string()).into()),
                });
            });
            return;
        }
        if let Some(app) = weak.upgrade() {
            app.set_history_mode(false);
            app.set_suggestions(Default::default());
            if !text.trim().is_empty() {
                report(&app, local.borrow().lib.add_search(text.trim()));
            }
            app.set_status("Mencari...".into());
            if app.get_offline() {
                let q = text.to_lowercase();
                let hits = local.borrow().offline_tracks().into_iter().filter(|t| {
                    format!("{} {}", t.title, t.artist).to_lowercase().contains(&q)
                });
                if let Ok(mut list) = list.lock() {
                    *list = hits.collect();
                }
                app.set_status("".into());
                app.invoke_view(0);
                return;
            }
        }
        let kind = weak.upgrade().map_or(0, |a| a.get_kind());
        let video = weak.upgrade().is_some_and(|a| a.get_video());
        let cols = local.borrow().cols.clone();
        let (src, weak, list, seq) = (src.clone(), weak.clone(), list.clone(), searching.clone());
        handle.spawn(async move {
            if kind != 0 {
                let found = src.search_collections(Kind::from_index(kind), &text).await;
                if seq.load(SeqCst) == id {
                    ui(&weak, move |app| match found {
                        Ok(found) => {
                            app.set_status(if found.is_empty() { "Tidak ada hasil." } else { "" }.into());
                            if let Ok(mut cols) = cols.lock() {
                                *cols = found;
                            }
                            app.invoke_view(0);
                        }
                        Err(e) => app.set_status(friendly(&e.to_string()).into()),
                    });
                }
                return;
            }
            let found = if video { src.search_videos(&text).await } else { src.search_tracks(&text).await };
            if seq.load(SeqCst) != id {
                return;
            }
            ui(&weak, move |app| match found {
                Ok(found) => {
                    app.set_status(if found.is_empty() { "Tidak ada hasil." } else { "" }.into());
                    if let Ok(mut list) = list.lock() {
                        *list = found;
                    }
                    app.invoke_view(0);
                }
                Err(e) => app.set_status(friendly(&e.to_string()).into()),
            });
        });
    });


    // Muat dan putar lagu aktif di antrean.
    let cache: StreamCache = Arc::default();
    let start: Rc<dyn Fn(Track, bool)> = {
        let (src, weak, out, handle, state) =
            (source.clone(), app.as_weak(), player.clone(), rt.handle().clone(), state.clone());
        Rc::new(move |track: Track, load: bool| {
            let id = loading.fetch_add(1, SeqCst) + 1;
            let mut resume = 0u32;
            if let Some(app) = weak.upgrade() {
                show_lyrics(&app, Vec::new(), "Memuat lirik...");
                if !app.get_offline() {
                    let (src, weak, seq, track) = (src.clone(), weak.clone(), loading.clone(), track.clone());
                    handle.spawn(async move {
                        let found = src.lyrics(&track).await;
                        ui(&weak, move |app| {
                            if seq.load(SeqCst) != id {
                                return;
                            }
                            match found {
                                Ok(lines) => show_lyrics(&app, lines, "Lirik tidak ditemukan."),
                                Err(e) => show_lyrics(&app, Vec::new(), &e.to_string()),
                            }
                        });
                    });
                } else {
                    show_lyrics(&app, Vec::new(), "Lirik tidak tersedia offline.");
                }
            }
            if let Some(app) = weak.upgrade() {
                if load {
                    report(&app, with(&out, |p| p.pause()));
                }
                show_now(&app, &track);
                app.set_duration(track.duration_secs.unwrap_or(0) as f32);
                app.set_position(0.0);
                app.set_status("Memuat...".into());
                let s = state.borrow();
                report(&app, s.lib.add_history(&track));
                s.loaded.set(true);
                fill_queue(&app, &s.queue);
                app.set_now_fav(s.lib.favorites().map(|f| f.iter().any(|x| x.id == track.id)).unwrap_or(false));
                resume = s.resume_at.take().filter(|(id, _)| *id == track.id).map_or(0, |(_, secs)| secs);
                report(&app, s.lib.set_setting("resume", ""));
                s.save_queue();
                app.set_cover(slint::Image::load_from_path(&ytm_download::cover(&s.dir, &track.id)).unwrap_or_default());
                if app.get_cover().size().width == 0 && !app.get_offline() {
                    // Cover lagu yang belum diunduh; hanya satu berkas, jadi ukurannya tetap kecil.
                    let (weak, seq, dir, tid) = (weak.clone(), loading.clone(), s.dir.join("cache").join("now"), track.id.clone());
                    handle.spawn_blocking(move || {
                        let url = format!("https://i.ytimg.com/vi/{tid}/mqdefault.jpg");
                        let Ok(bytes) = ureq::get(url).call().and_then(|mut r| r.body_mut().read_to_vec()) else {
                            return;
                        };
                        let _ = std::fs::remove_dir_all(&dir);
                        let path = dir.join(format!("{tid}.jpg"));
                        if std::fs::create_dir_all(&dir).is_err() || std::fs::write(&path, bytes).is_err() {
                            return;
                        }
                        ui(&weak, move |app| {
                            if seq.load(SeqCst) == id {
                                app.set_cover(slint::Image::load_from_path(&path).unwrap_or_default());
                            }
                        });
                    });
                }
                if !load {
                    app.set_status("".into());
                    return;
                }
                let (tracks, at) = s.player_queue(app.get_offline());
                if tracks.is_empty() {
                    return app.set_status("Lagu ini belum diunduh.".into());
                }
                let local = |t: &Track| s.local(t);
                match with(&out, |p| p.load_queue(&tracks, at, s.queue.repeat, &local)) {
                    Ok(true) => {
                        if resume > 0 {
                            report(&app, with(&out, |p| p.seek(resume)));
                        }
                        return;
                    }
                    Ok(false) => {}
                    Err(e) => return app.set_status(friendly(&e.to_string()).into()),
                }
                let file = ytm_download::file(&s.dir, &track.id);
                if file.is_file() {
                    let info = StreamInfo { url: file.to_string_lossy().into(), user_agent: String::new() };
                    report(&app, with(&out, |p| p.load(&info)));
                    return;
                }
                if app.get_offline() {
                    app.set_status("Lagu ini belum diunduh.".into());
                    return;
                }
            }
            // Bagian bukan musik (SponsorBlock) untuk lagu ini; gagal memuat berarti tidak ada yang dilewati.
            let skips = state.borrow().skips.clone();
            if let Ok(mut g) = skips.lock() {
                *g = (track.id.clone(), Vec::new());
            }
            {
                let (src, tid, skips) = (src.clone(), track.id.clone(), skips.clone());
                handle.spawn(async move {
                    let found = src.skip_segments(&tid).await.unwrap_or_default();
                    if let Ok(mut g) = skips.lock()
                        && g.0 == tid
                    {
                        g.1 = found;
                    }
                });
            }
            let upcoming: Vec<Track> = {
                let s = state.borrow();
                s.queue.upcoming(2).into_iter().filter(|t| s.local(t).is_none()).collect()
            };
            let (src, weak, out, seq, cache) = (src.clone(), weak.clone(), out.clone(), loading.clone(), cache.clone());
            handle.spawn(async move {
                let result = cached_stream(&src, &cache, &track.id).await;
                if seq.load(SeqCst) != id {
                    return;
                }
                let result = result
                    .and_then(|s| with(&out, |p| p.load(&s)))
                    .and_then(|()| if resume > 0 { with(&out, |p| p.seek(resume)) } else { Ok(()) });
                ui(&weak, move |app| report(&app, result));
                // Muat URL lagu berikutnya lebih awal agar pergantian lagu cepat.
                for next in upcoming {
                    if seq.load(SeqCst) != id {
                        break;
                    }
                    // Gagal memuat lebih awal tidak masalah; nanti dicoba lagi saat lagunya dipilih.
                    let _ = cached_stream(&src, &cache, &next.id).await;
                }
            });
        })
    };

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_forget(move |term| {
        if let Some(app) = weak.upgrade() {
            let s = st.borrow();
            report(&app, s.lib.forget_search(&term));
            show_history(&app, &s.lib);
        }
    });
    let (weak, st) = (app.as_weak(), state.clone());
    app.on_clear_history(move || {
        if let Some(app) = weak.upgrade() {
            let s = st.borrow();
            report(&app, s.lib.clear_searches());
            show_history(&app, &s.lib);
        }
    });

    // Kirim ulang urutan antrean ke pemutar setelah acak, ulang, atau perubahan isi.
    let sync: Rc<dyn Fn()> = {
        let (weak, st, out) = (app.as_weak(), state.clone(), player.clone());
        Rc::new(move || {
            let Some(app) = weak.upgrade() else { return };
            let s = st.borrow();
            s.save_queue();
            fill_queue(&app, &s.queue);
            if s.queue.current().is_none() {
                return;
            }
            let (tracks, at) = s.player_queue(app.get_offline());
            if tracks.is_empty() {
                return;
            }
            let local = |t: &Track| s.local(t);
            report(&app, with(&out, |p| p.sync_queue(&tracks, at, s.queue.repeat, &local)));
        })
    };

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_list_pick(move |i| {
        let Some(app) = weak.upgrade() else { return };
        let list = st.borrow().home_lists.get(i as usize).cloned();
        if let Some(list) = list {
            app.set_target(list.1.as_str().into());
            st.borrow_mut().open = Some(list);
            app.invoke_view(5);
        }
    });
    let (weak, st) = (app.as_weak(), state.clone());
    app.on_cycle_country(move || {
        let Some(app) = weak.upgrade() else { return };
        app.set_country((app.get_country() + 1) % 7);
        if let Ok(mut c) = st.borrow().charts.lock() {
            c.clear();
        }
        app.invoke_explore(0);
    });

    let (weak, st, out) = (app.as_weak(), state.clone(), player.clone());
    app.on_tick(move |secs| {
        if secs > 0
            && let Some(app) = weak.upgrade()
            && app.get_skip_nonmusic()
        {
            let s = st.borrow();
            let current = s.queue.current().map(|t| t.id.clone());
            let jump = s.skips.lock().ok().and_then(|g| {
                if Some(&g.0) != current.as_ref() {
                    return None;
                }
                let now = secs as u32;
                g.1.iter().find(|(a, b)| now >= *a && now < *b).map(|(_, b)| *b)
            });
            if let Some(end) = jump {
                if end + 2 >= app.get_duration() as u32 {
                    app.invoke_next(true); // bagian terakhir: langsung ke lagu berikutnya
                } else {
                    report(&app, with(&out, |p| p.seek(end)));
                }
                return;
            }
        }
        // Posisi disimpan tiap 10 detik agar bisa dilanjutkan setelah aplikasi dibuka lagi.
        if secs <= 0 || secs % 10 != 0 {
            return;
        }
        if let Some(app) = weak.upgrade() {
            let s = st.borrow();
            if let Some(t) = s.queue.current() {
                report(&app, s.lib.set_setting("resume", &format!("{}:{secs}", t.id)));
            }
        }
    });

    let (weak, st, src, handle) = (app.as_weak(), state.clone(), source.clone(), rt.handle().clone());
    app.on_radio(move |i| {
        let Some(app) = weak.upgrade() else { return };
        let (track, buf) = {
            let s = st.borrow();
            (s.shown.get(i as usize).cloned(), s.radio_buf.clone())
        };
        let Some(track) = track else { return };
        app.set_status("Menyiapkan radio...".into());
        let (src, weak) = (src.clone(), weak.clone());
        handle.spawn(async move {
            let found = src.radio(&track.id).await;
            ui(&weak, move |app| match found {
                Ok(mut list) => {
                    list.retain(|t| t.id != track.id);
                    list.insert(0, track);
                    if let Ok(mut b) = buf.lock() {
                        *b = list;
                    }
                    app.set_status("".into());
                    app.invoke_radio_ready();
                }
                Err(e) => app.set_status(friendly(&e.to_string()).into()),
            });
        });
    });
    let (weak, st, play) = (app.as_weak(), state.clone(), start.clone());
    app.on_radio_ready(move || {
        let track = {
            let s = &mut *st.borrow_mut();
            let list = s.radio_buf.lock().map(|b| b.clone()).unwrap_or_default();
            s.queue.set_shuffle(false);
            s.queue.set(list, 0);
            s.queue.current().cloned()
        };
        if let Some(app) = weak.upgrade() {
            apply_modes(&app, &st.borrow().queue);
        }
        if let Some(t) = track {
            play(t, true);
        }
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_queue_open(move || {
        if let Some(app) = weak.upgrade() {
            fill_queue(&app, &st.borrow().queue);
        }
    });
    let (st, play) = (state.clone(), start.clone());
    app.on_queue_jump(move |k| {
        let track = st.borrow_mut().queue.jump_order(k.max(0) as usize).cloned();
        if let Some(t) = track {
            play(t, true);
        }
    });
    let (weak, st, resync) = (app.as_weak(), state.clone(), sync.clone());
    app.on_queue_remove(move |k| {
        st.borrow_mut().queue.remove_order(k.max(0) as usize);
        if let Some(app) = weak.upgrade() {
            fill_queue(&app, &st.borrow().queue);
        }
        resync();
    });

    // "Putar semua" / "Acak" untuk daftar yang sedang tampil, dan kartu di Beranda.
    let (weak, st, play) = (app.as_weak(), state.clone(), start.clone());
    app.on_play_all(move |shuffle| {
        let track = {
            let s = &mut *st.borrow_mut();
            if s.shown.is_empty() {
                return;
            }
            let list = s.shown.clone();
            s.queue.set_shuffle(false);
            s.queue.set(list, 0);
            if shuffle {
                s.queue.set_shuffle(true);
            }
            s.queue.current().cloned()
        };
        if let Some(app) = weak.upgrade() {
            apply_modes(&app, &st.borrow().queue);
        }
        if let Some(t) = track {
            play(t, true);
        }
    });
    let (st, play) = (state.clone(), start.clone());
    app.on_shelf_pick(move |shelf, i| {
        let track = {
            let s = &mut *st.borrow_mut();
            let list = if shelf == 0 { s.home_recent.clone() } else { s.home_fav.clone() };
            s.queue.set(list, i as usize);
            s.queue.current().cloned()
        };
        if let Some(t) = track {
            play(t, true);
        }
    });

    let browse = source.clone();
    let updater = source.clone();
    let pump: Rc<dyn Fn()> = {
        let (src, weak, handle, st) = (source, app.as_weak(), rt.handle().clone(), state.clone());
        Rc::new(move || {
            let Some(app) = weak.upgrade() else { return };
            let s = &mut *st.borrow_mut();
            if app.get_offline() || s.job.is_some() {
                return;
            }
            let queued = s.lib.downloads().ok().and_then(|l| l.into_iter().find(|d| d.state == "queued"));
            let Some(d) = queued else { return };
            if dir_size(&s.dir) >= DOWNLOAD_LIMIT {
                report(&app, s.lib.set_download_state(&d.track.id, "error"));
                app.set_status("Penyimpanan unduhan penuh (batas 2 GB).".into());
                return;
            }
            let stop = Arc::new(AtomicBool::new(false));
            keep_alive(true);
            s.job = Some((d.track.id.clone(), stop.clone(), 0));
            let (src, weak, dir) = (src.clone(), weak.clone(), s.dir.clone());
            handle.spawn(async move {
                let w = weak.clone();
                let progress = move |p| ui(&w, move |app| app.invoke_progress(p));
                let r = ytm_download::download(src, &dir, d.track.clone(), d.high, stop, progress).await;
                ui(&weak, move |app| match r {
                    Ok(done) => app.invoke_done(done, "".into()),
                    Err(e) => app.invoke_done(false, e.to_string().into()),
                });
            });
        })
    };

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_progress(move |p| {
        if let Some((_, _, percent)) = st.borrow_mut().job.as_mut() {
            *percent = p;
        }
        if let Some(app) = weak.upgrade()
            && app.get_page() == 6
        {
            app.invoke_view(6);
        }
    });
    let (weak, st, again) = (app.as_weak(), state.clone(), pump.clone());
    app.on_done(move |finished, error| {
        let Some(app) = weak.upgrade() else { return };
        let job = st.borrow_mut().job.take();
        if let Some((id, ..)) = job {
            let state = if finished { "done" } else if !error.is_empty() { "error" } else { "" };
            if !state.is_empty() {
                report(&app, st.borrow().lib.set_download_state(&id, state));
            }
            if !error.is_empty() {
                app.set_status(friendly(&error).into());
            }
        }
        again();
        if st.borrow().job.is_none() {
            keep_alive(false);
        }
        app.invoke_view(app.get_page());
    });

    let (weak, st, found, again) = (app.as_weak(), state.clone(), results, pump.clone());
    let (handle, thumb_seq) = (rt.handle().clone(), Arc::new(AtomicU64::new(0)));
    app.on_view(move |page| {
        again(); // mis. mode offline baru dimatikan
        if let Some(app) = weak.upgrade() {
            app.set_page(page);
            let r = st.borrow_mut().show(&app, &found);
            report(&app, r);
            if page == 0 && app.get_qtext().is_empty() {
                show_history(&app, &st.borrow().lib);
            }
            let s = st.borrow();
            let tracks_shown = !(page == 4 || page == 10 || page == 13 || page == 11 || (page == 0 && app.get_kind() > 0));
            let mut ids: Vec<(u8, usize, String)> = if tracks_shown {
                s.shown.iter().enumerate().map(|(i, t)| (0, i, t.id.clone())).collect()
            } else {
                Vec::new()
            };
            if page == 11 {
                ids.extend(s.home_thumbs.clone());
            }
            thumbs(&handle, &weak, s.dir.join("cache").join("thumbs"), ids, &thumb_seq);
        }
    });

    // Membuka album/playlist (daftar lagunya) atau artis (halaman artis).
    let open: Rc<dyn Fn(Collection)> = {
        let (weak, st, src, handle) = (app.as_weak(), state.clone(), browse.clone(), rt.handle().clone());
        Rc::new(move |c: Collection| {
            let Some(app) = weak.upgrade() else { return };
            let (opened, artist_tracks, artist_albums) = {
                let s = st.borrow();
                (s.opened.clone(), s.artist_tracks.clone(), s.artist_albums.clone())
            };
            app.set_status("Memuat...".into());
            let (src, weak) = (src.clone(), weak.clone());
            if c.kind == Kind::Artist {
                app.set_artist_back(app.get_page());
                handle.spawn(async move {
                    let found = src.artist(&c.id).await;
                    ui(&weak, move |app| match found {
                        Ok(page) => {
                            app.set_status("".into());
                            app.set_artist_name(page.name.as_str().into());
                            if let (Ok(mut t), Ok(mut a)) = (artist_tracks.lock(), artist_albums.lock()) {
                                *t = page.tracks;
                                *a = page.albums;
                            }
                            app.invoke_view(12);
                        }
                        Err(e) => app.set_status(friendly(&e.to_string()).into()),
                    });
                });
            } else {
                app.set_back(app.get_page());
                handle.spawn(async move {
                    let found = src.collection_tracks(&c).await;
                    ui(&weak, move |app| match found {
                        Ok(tracks) => {
                            app.set_status("".into());
                            if let Ok(mut opened) = opened.lock() {
                                *opened = tracks;
                            }
                            app.invoke_view(8);
                        }
                        Err(e) => app.set_status(friendly(&e.to_string()).into()),
                    });
                });
            }
        })
    };

    let (weak, st, src, handle) = (app.as_weak(), state.clone(), browse.clone(), rt.handle().clone());
    app.on_explore(move |which| {
        let Some(app) = weak.upgrade() else { return };
        let (charts, cols) = {
            let s = st.borrow();
            (s.charts.clone(), s.cols.clone())
        };
        let country = [None, Some("ID"), Some("US"), Some("JP"), Some("KR"), Some("GB"), Some("IN")][app.get_country().clamp(0, 6) as usize];
        let have_charts = charts.lock().map(|c| !c.is_empty()).unwrap_or(false);
        if which == 1 {
            // Daftar album pencarian tidak boleh tampil di halaman ini.
            if let Ok(mut c) = cols.lock() {
                c.clear();
            }
        }
        app.invoke_view(if which == 0 { 9 } else { 10 });
        if which == 0 && have_charts {
            return;
        }
        app.set_status("Memuat...".into());
        let weak = weak.clone();
        let src = src.clone();
        handle.spawn(async move {
            if which == 0 {
                let found = src.charts(country).await;
                ui(&weak, move |app| match found {
                    Ok(tracks) => {
                        if let Ok(mut c) = charts.lock() {
                            *c = tracks;
                        }
                        app.set_status("".into());
                        if app.get_page() == 9 {
                            app.invoke_view(9);
                        }
                    }
                    Err(e) => app.set_status(friendly(&e.to_string()).into()),
                });
            } else {
                let found = src.new_albums().await;
                ui(&weak, move |app| match found {
                    Ok(albums) => {
                        if let Ok(mut c) = cols.lock() {
                            *c = albums;
                        }
                        app.set_status("".into());
                        if app.get_page() == 10 {
                            app.invoke_view(10);
                        }
                    }
                    Err(e) => app.set_status(friendly(&e.to_string()).into()),
                });
            }
        });
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_pref_changed(move || {
        if let Some(app) = weak.upgrade() {
            let s = st.borrow();
            let flag = |on: bool| if on { "1" } else { "0" };
            report(&app, s.lib.set_setting("auto_update", flag(app.get_auto_update())));
            report(&app, s.lib.set_setting("skip_nonmusic", flag(app.get_skip_nonmusic())));
        }
    });
    let (weak, st) = (app.as_weak(), state.clone());
    app.on_fav_current(move || {
        let (Some(app), s) = (weak.upgrade(), st.borrow()) else { return };
        if let Some(t) = s.queue.current().cloned() {
            report(&app, s.lib.toggle_favorite(&t));
            app.set_now_fav(s.lib.favorites().map(|f| f.iter().any(|x| x.id == t.id)).unwrap_or(false));
        }
    });
    let (weak, st, again) = (app.as_weak(), state.clone(), pump.clone());
    app.on_download_current(move || {
        let (Some(app), s) = (weak.upgrade(), st.borrow()) else { return };
        if let Some(t) = s.queue.current().cloned() {
            report(&app, s.lib.queue_download(&t, app.get_hq()));
            app.set_status("Ditambahkan ke unduhan.".into());
        }
        drop(s);
        again();
    });
    let (weak, st, src, handle) = (app.as_weak(), state.clone(), browse.clone(), rt.handle().clone());
    app.on_related_open(move || {
        let (Some(app), s) = (weak.upgrade(), st.borrow()) else { return };
        let (Some(track), buf) = (s.queue.current().cloned(), s.related.clone()) else { return };
        drop(s);
        app.set_related_rows(Default::default());
        let (src, weak) = (src.clone(), weak.clone());
        handle.spawn(async move {
            let found = src.radio(&track.id).await;
            ui(&weak, move |app| match found {
                Ok(mut list) => {
                    list.retain(|t| t.id != track.id);
                    let rows: Vec<Row> = list
                        .iter()
                        .map(|t| Row { title: t.title.as_str().into(), detail: t.artist.as_str().into(), fav: false, thumb: Default::default() })
                        .collect();
                    if let Ok(mut b) = buf.lock() {
                        *b = list;
                    }
                    app.set_related_rows(ModelRc::new(VecModel::from(rows)));
                }
                Err(e) => app.set_status(friendly(&e.to_string()).into()),
            });
        });
    });
    let (st, play) = (state.clone(), start.clone());
    app.on_related_pick(move |i| {
        let track = {
            let s = &mut *st.borrow_mut();
            let list = s.related.lock().map(|b| b.clone()).unwrap_or_default();
            s.queue.set(list, i.max(0) as usize);
            s.queue.current().cloned()
        };
        if let Some(t) = track {
            play(t, true);
        }
    });
    let weak = app.as_weak();
    app.on_mood(move |name| {
        let Some(app) = weak.upgrade() else { return };
        let word = match name.as_str() {
            "Olahraga" => "workout",
            "Santai" => "relax chill",
            "Semangat" => "energize",
            "Perjalanan" => "commute",
            "Fokus" => "focus",
            _ => "party",
        };
        // Suasana dicari sebagai playlist.
        app.set_kind(3);
        app.set_video(false);
        app.set_qtext(format!("{word} playlist").into());
        app.invoke_view(0);
        app.invoke_search(app.get_qtext());
    });

    let (weak, st, play) = (app.as_weak(), state.clone(), start.clone());
    app.on_pick(move |i| {
        let (Some(app), i) = (weak.upgrade(), i as usize) else { return };
        let page = app.get_page();
        if (page == 0 && app.get_kind() > 0) || page == 10 || page == 13 {
            let chosen = {
                let s = st.borrow();
                let list = if page == 13 { &s.artist_albums } else { &s.cols };
                list.lock().ok().and_then(|c| c.get(i).cloned())
            };
            if let Some(collection) = chosen {
                open(collection);
            }
            return;
        }
        if app.get_page() == 4 {
            let list = st.borrow().lists.get(i).cloned();
            if let Some(list) = list {
                app.set_target(list.1.as_str().into());
                st.borrow_mut().open = Some(list);
                app.invoke_view(5);
            }
            return;
        }
        let track = {
            let s = &mut *st.borrow_mut();
            if app.get_page() == 1 {
                s.queue.jump(i).cloned()
            } else {
                s.queue.set(s.shown.clone(), i);
                s.queue.current().cloned()
            }
        };
        if let Some(t) = track {
            play(t, true);
        }
    });

    let (weak, st, again, resync) = (app.as_weak(), state.clone(), pump.clone(), sync.clone());
    app.on_act(move |i, action| {
        let Some(app) = weak.upgrade() else { return };
        let r = st.borrow_mut().act(&app, i as usize, action);
        report(&app, r);
        if action == 2 || (action == 3 && app.get_page() == 1) {
            resync();
        }
        again();
        app.invoke_view(app.get_page());
    });

    let (weak, st) = (app.as_weak(), state.clone());
    app.on_create(move |name| {
        let Some(app) = weak.upgrade() else { return };
        if !name.trim().is_empty() {
            let r = st.borrow().lib.create_playlist(name.trim());
            report(&app, r);
            app.invoke_view(4);
        }
    });

    let (st, play, weak) = (state.clone(), start.clone(), app.as_weak());
    app.on_next(move |auto| {
        let track = st.borrow_mut().queue.next(auto).cloned();
        if let Some(t) = track {
            play(t, true);
        } else if let Some(app) = weak.upgrade() {
            app.set_status("Akhir antrean.".into());
        }
    });
    let (st, play) = (state.clone(), start.clone());
    app.on_prev(move || {
        let track = st.borrow_mut().queue.prev().cloned();
        if let Some(t) = track {
            play(t, true);
        }
    });

    let (weak, st, resync) = (app.as_weak(), state.clone(), sync.clone());
    app.on_shuffle(move || {
        {
            let q = &mut st.borrow_mut().queue;
            q.set_shuffle(!q.shuffle);
            if let Some(app) = weak.upgrade() {
                apply_modes(&app, q);
            }
        }
        resync();
    });
    let (weak, st) = (app.as_weak(), state.clone());
    app.on_repeat(move || {
        {
            let q = &mut st.borrow_mut().queue;
            q.cycle_repeat();
            if let Some(app) = weak.upgrade() {
                apply_modes(&app, q);
            }
        }
        sync();
    });
    apply_modes(&app, &state.borrow().queue);

    let weak = app.as_weak();
    app.on_cycle_kind(move || {
        if let Some(app) = weak.upgrade() {
            app.set_kind((app.get_kind() + 1) % 4);
            app.set_status("Ketik lalu tekan Enter.".into());
        }
    });

    let (weak, out, preset) = (app.as_weak(), player.clone(), Cell::new(0u8));
    app.on_cycle_eq(move || {
        const NAMES: [&str; 4] = ["datar", "bass", "vokal", "treble"];
        let next = (preset.get() + 1) % 4;
        preset.set(next);
        if let Some(app) = weak.upgrade() {
            app.set_eq(format!("EQ: {}", NAMES[usize::from(next)]).into());
            report(&app, with(&out, |p| p.set_equalizer(next)));
        }
    });

    let (st, play) = (state.clone(), start.clone());
    app.on_advanced(move |id| {
        let track = {
            let q = &mut st.borrow_mut().queue;
            if q.current().is_some_and(|t| t.id == id.as_str()) {
                return;
            }
            let index = q.items().iter().position(|t| t.id == id.as_str());
            index.and_then(|i| q.jump(i).cloned())
        };
        if let Some(t) = track {
            play(t, false);
        }
    });

    let (weak, out) = (app.as_weak(), player.clone());
    let speed = Cell::new(2usize);
    app.on_cycle_speed(move || {
        const SPEEDS: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
        let next = (speed.get() + 1) % SPEEDS.len();
        speed.set(next);
        if let Some(app) = weak.upgrade() {
            app.set_speed(format!("{}x", SPEEDS[next]).into());
            report(&app, with(&out, |p| p.set_speed(SPEEDS[next])));
        }
    });

    let (weak, out, handle) = (app.as_weak(), player.clone(), rt.handle().clone());
    let choice = Cell::new(0usize);
    let after_song = stop_after.clone();
    let timer = Arc::new(AtomicU64::new(0));
    app.on_cycle_sleep(move || {
        const MINUTES: [u64; 5] = [0, 15, 30, 60, 0]; // yang terakhir: setelah lagu ini
        let next = (choice.get() + 1) % MINUTES.len();
        choice.set(next);
        let minutes = MINUTES[next];
        // Menaikkan nomor urut membatalkan timer sebelumnya.
        let id = timer.fetch_add(1, SeqCst) + 1;
        if let Some(app) = weak.upgrade() {
            let label = match next {
                0 => "Tidur: mati".to_string(),
                4 => "Tidur: setelah lagu ini".to_string(),
                _ => format!("Tidur: {minutes} mnt"),
            };
            app.set_sleep(label.into());
        }
        after_song.store(next == 4, SeqCst);
        if let Some(app) = weak.upgrade() {
            report(&app, with(&out, |p| p.set_stop_after(next == 4)));
        }
        if minutes == 0 {
            return;
        }
        let (weak, out, timer) = (weak.clone(), out.clone(), timer.clone());
        handle.spawn(async move {
            tokio::time::sleep(Duration::from_secs(minutes * 60)).await;
            if timer.load(SeqCst) != id {
                return;
            }
            let result = with(&out, |p| p.pause());
            ui(&weak, move |app| {
                app.set_sleep("Tidur: mati".into());
                report(&app, result);
            });
        });
    });

    let (weak, out, st, play) = (app.as_weak(), player.clone(), state.clone(), start.clone());
    app.on_toggle(move || {
        // Antrean hasil pemulihan belum dimuat ke pemutar: mulai dari lagu aktif.
        let pending = {
            let s = st.borrow();
            if s.loaded.get() { None } else { s.queue.current().cloned() }
        };
        if let Some(track) = pending {
            play(track, true);
            return;
        }
        if let Some(app) = weak.upgrade() {
            let playing = app.get_playing();
            report(&app, with(&out, |p| if playing { p.pause() } else { p.play() }));
        }
    });

    let (weak, out) = (app.as_weak(), player);
    app.on_seek(move |v| {
        if let Some(app) = weak.upgrade() {
            report(&app, with(&out, |p| p.seek(v as u32)));
        }
    });

    app.invoke_view(11);
    {
        let restored = state.borrow().lib.load_queue();
        if let Ok((tracks, at, shuffle, repeat)) = restored {
            let repeat = match repeat {
                1 => Repeat::All,
                2 => Repeat::One,
                _ => Repeat::Off,
            };
            let mut s = state.borrow_mut();
            s.queue.restore(tracks, at, shuffle, repeat);
            apply_modes(&app, &s.queue);
            let saved = s.lib.setting("resume").and_then(|v| {
                let (id, secs) = v.rsplit_once(':')?;
                Some((id.to_string(), secs.parse::<u32>().ok()?))
            });
            if let (Some((id, secs)), Some(t)) = (saved, s.queue.current())
                && t.id == id
                && secs > 0
            {
                app.set_position(secs as f32);
                s.resume_at.set(Some((id, secs)));
            }
            if let Some(t) = s.queue.current() {
                show_now(&app, t);
                app.set_duration(t.duration_secs.unwrap_or(0) as f32);
            }
        }
    }
    // Perbarui yt-dlp dari GitHub paling sering sekali sehari.
    {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let s = state.borrow();
        let last = s.lib.setting("ytdlp_checked").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        if now.saturating_sub(last) > 24 * 3600 {
            report(&app, s.lib.set_setting("ytdlp_checked", &now.to_string()));
            let weak = app.as_weak();
            rt.spawn(async move {
                if let Ok(text) = updater.refresh_tools().await
                    && (text.contains("Updated") || text.contains("Updating"))
                {
                    ui(&weak, |app| app.set_status("yt-dlp diperbarui ke versi terbaru.".into()));
                }
            });
        }
    }
    // Pembaruan aplikasi dari GitHub Releases: otomatis sekali sehari, atau lewat Setelan.
    app.set_app_version(env!("CARGO_PKG_VERSION").into());
    let found: Arc<Mutex<Option<ytm_update::Release>>> = Arc::default();
    let check: Rc<dyn Fn(bool)> = {
        let (weak, slot) = (app.as_weak(), found.clone());
        let handle = rt.handle().clone();
        Rc::new(move |manual: bool| {
            if manual && let Some(app) = weak.upgrade() {
                app.set_update_text("Memeriksa pembaruan...".into());
            }
            let (weak, slot) = (weak.clone(), slot.clone());
            handle.spawn_blocking(move || {
                let result = ytm_update::check(env!("CARGO_PKG_VERSION"), if cfg!(target_os = "android") { ".apk" } else { ".exe" });
                ui(&weak, move |app| match result {
                    Ok(Some(release)) => {
                        app.set_update_text(format!("Versi {} tersedia.", release.version).into());
                        app.set_update_available(true);
                        if !manual {
                            app.set_update_popup(true);
                        }
                        if let Ok(mut s) = slot.lock() {
                            *s = Some(release);
                        }
                    }
                    Ok(None) if manual => app.set_update_text("Sudah memakai versi terbaru.".into()),
                    Err(e) if manual => app.set_update_text(e.to_string().into()),
                    _ => {}
                });
            });
        })
    };
    let again = check.clone();
    app.on_check_update(move || again(true));
    let (weak, slot, apk, handle) = (app.as_weak(), found.clone(), state.borrow().dir.join("pembaruan.apk"), rt.handle().clone());
    app.on_apply_update(move || {
        let release = slot.lock().ok().and_then(|s| s.clone());
        let Some(release) = release else { return };
        if let Some(app) = weak.upgrade() {
            app.set_update_text(format!("Mengunduh versi {}...", release.version).into());
        }
        let (weak, apk) = (weak.clone(), apk.clone());
        handle.spawn_blocking(move || {
            #[cfg(not(target_os = "android"))]
            let result = ytm_update::apply_windows(&release).map(|()| "Pembaruan terpasang. Tutup lalu buka lagi aplikasi.".to_string());
            #[cfg(target_os = "android")]
            let result = ytm_update::download(&release, &apk)
                .and_then(|()| ytm_bridge::call("installapk", &[&apk.to_string_lossy()]).map_err(Error::Source))
                .map(|_| "Pemasang Android dibuka. Izinkan pemasangan dari aplikasi ini bila diminta.".to_string());
            #[cfg(not(target_os = "android"))]
            let _ = &apk;
            ui(&weak, move |app| match result {
                Ok(text) => {
                    app.set_update_available(false);
                    app.set_update_text(text.into());
                }
                Err(e) => app.set_update_text(e.to_string().into()),
            });
        });
    });
    {
        // Pengaturan: periksa pembaruan tiap dibuka, dan lompati bagian bukan musik (keduanya aktif bawaan).
        let s = state.borrow();
        let on = s.lib.setting("auto_update").is_none_or(|v| v != "0");
        app.set_auto_update(on);
        app.set_skip_nonmusic(s.lib.setting("skip_nonmusic").is_none_or(|v| v != "0"));
        if on {
            check(false);
        }
    }
    pump(); // lanjutkan unduhan yang tertunda
    #[cfg(target_os = "android")]
    app.set_inset(28.0);
    let _integration = hook(&app);
    app.run()?;
    Ok(())
}

struct State {
    lib: ytm_db::Library,
    queue: Queue,
    shown: Vec<Track>,
    lists: Vec<(i64, String)>,
    open: Option<(i64, String)>,
    charts: Arc<Mutex<Vec<Track>>>,
    artist_tracks: Arc<Mutex<Vec<Track>>>,
    artist_albums: Arc<Mutex<Vec<Collection>>>,
    home_recent: Vec<Track>,
    home_fav: Vec<Track>,
    home_thumbs: Vec<(u8, usize, String)>,
    home_lists: Vec<(i64, String)>,
    radio_buf: Arc<Mutex<Vec<Track>>>,
    skips: Arc<Mutex<(String, Vec<(u32, u32)>)>>,
    related: Arc<Mutex<Vec<Track>>>,
    resume_at: Cell<Option<(String, u32)>>,
    cols: Arc<Mutex<Vec<Collection>>>,
    opened: Arc<Mutex<Vec<Track>>>,
    loaded: std::cell::Cell<bool>,
    dir: PathBuf,
    job: Option<(String, Arc<AtomicBool>, i32)>,
}

impl State {
    /// Antrean disimpan agar pulih saat aplikasi dibuka lagi.
    fn save_queue(&self) {
        let (tracks, at) = self.queue.ordered();
        let repeat = match self.queue.repeat {
            Repeat::Off => 0,
            Repeat::All => 1,
            Repeat::One => 2,
        };
        // Gagal menyimpan tidak mengganggu pemutaran.
        let _ = self.lib.save_queue(&tracks, at, self.queue.shuffle, repeat);
    }

    fn local(&self, t: &Track) -> Option<String> {
        let f = ytm_download::file(&self.dir, &t.id);
        f.is_file().then(|| f.to_string_lossy().into_owned())
    }

    /// Antrean menurut urutan putar; saat offline hanya lagu yang sudah diunduh.
    fn player_queue(&self, offline: bool) -> (Vec<Track>, usize) {
        let (mut tracks, mut at) = self.queue.ordered();
        if offline {
            let current = tracks.get(at).map(|t| t.id.clone());
            tracks.retain(|t| self.local(t).is_some());
            at = tracks.iter().position(|t| Some(&t.id) == current.as_ref()).unwrap_or(0);
        }
        (tracks, at)
    }

    fn offline_tracks(&self) -> Vec<Track> {
        let all = self.lib.downloads().unwrap_or_default();
        all.into_iter().filter(|d| d.state == "done").map(|d| d.track).collect()
    }

    fn show(&mut self, app: &App, found: &Mutex<Vec<Track>>) -> ytm_core::Result<()> {
        let page = app.get_page();
        let kind = app.get_kind();
        app.set_listing(page == 4 || page == 10 || page == 13 || (page == 0 && kind > 0));
        self.shown = match (page, &self.open) {
            (0, _) if kind > 0 => Vec::new(),
            (9, _) => self.charts.lock().map(|l| l.clone()).unwrap_or_default(),
            (12, _) => self.artist_tracks.lock().map(|l| l.clone()).unwrap_or_default(),
            (8, _) => self.opened.lock().map(|l| l.clone()).unwrap_or_default(),
            (0, _) => found.lock().map(|l| l.clone()).unwrap_or_default(),
            (1, _) => self.queue.items().to_vec(),
            (2, _) => self.lib.favorites()?,
            (3, _) => self.lib.history()?,
            (6, _) => self.lib.downloads()?.into_iter().map(|d| d.track).collect(),
            (5, Some((id, _))) => self.lib.playlist_tracks(*id)?,
            _ => Vec::new(),
        };
        let mut rows: Vec<Row> = if (page == 0 && kind > 0) || page == 10 || page == 13 {
            let list = if page == 13 { &self.artist_albums } else { &self.cols };
            let cols = list.lock().map(|c| c.clone()).unwrap_or_default();
            cols.iter()
                .map(|c| Row { title: c.title.as_str().into(), detail: c.subtitle.as_str().into(), fav: false, thumb: Default::default() })
                .collect()
        } else if page == 4 {
            self.lists = self.lib.playlists()?;
            self.lists
                .iter()
                .map(|(_, name)| Row { title: name.as_str().into(), detail: "Playlist".into(), fav: false, thumb: Default::default() })
                .collect()
        } else {
            let favs = self.lib.favorites()?;
            self.shown
                .iter()
                .map(|t| Row {
                    title: t.title.as_str().into(),
                    detail: self.detail(page, t).into(),
                    fav: favs.iter().any(|f| f.id == t.id),
                    thumb: Default::default(),
                })
                .collect()
        };
        // Baris kosong di akhir agar lagu terakhir tidak tertutup tombol mengambang.
        if matches!(page, 2 | 5 | 8 | 12) && !rows.is_empty() {
            rows.push(Row { title: "".into(), detail: "".into(), fav: false, thumb: Default::default() });
        }
        app.set_tracks(ModelRc::new(VecModel::from(rows)));
        if page == 11 {
            // Rak di Beranda: terakhir diputar dan favorit.
            let recent: Vec<Track> = self.lib.history()?.into_iter().take(15).collect();
            let fav: Vec<Track> = self.lib.favorites()?.into_iter().take(15).collect();
            let rows = |list: &[Track]| -> ModelRc<Row> {
                let rows: Vec<Row> = list
                    .iter()
                    .map(|t| Row { title: t.title.as_str().into(), detail: t.artist.as_str().into(), fav: false, thumb: Default::default() })
                    .collect();
                ModelRc::new(VecModel::from(rows))
            };
            app.set_shelf_recent(rows(&recent));
            app.set_shelf_fav(rows(&fav));
            self.home_lists = self.lib.playlists()?;
            let lists: Vec<Row> = self
                .home_lists
                .iter()
                .map(|(_, name)| Row { title: name.as_str().into(), detail: "Playlist".into(), fav: false, thumb: Default::default() })
                .collect();
            app.set_shelf_lists(ModelRc::new(VecModel::from(lists)));
            let tagged = |tag: u8, list: &[Track]| -> Vec<(u8, usize, String)> {
                list.iter().enumerate().map(|(i, t)| (tag, i, t.id.clone())).collect()
            };
            self.home_thumbs = [tagged(1, &recent), tagged(2, &fav)].concat();
            self.home_recent = recent;
            self.home_fav = fav;
        }
        Ok(())
    }

    fn detail(&self, page: i32, t: &Track) -> String {
        let base = format!("{} · {}", t.artist, clock(t.duration_secs));
        let found = self.lib.downloads().unwrap_or_default().into_iter().find(|d| d.track.id == t.id);
        let Some(d) = found else { return base };
        match &self.job {
            Some((id, _, p)) if *id == t.id && d.state == "queued" => format!("{base} · mengunduh {p}%"),
            _ if d.state == "done" => format!("{base} · ✓"),
            _ if page != 6 => base,
            _ => {
                let label = match d.state.as_str() {
                    "paused" => "dijeda",
                    "error" => "gagal, tekan Jeda/Lanjut",
                    _ => "menunggu",
                };
                format!("{base} · {label}")
            }
        }
    }

    fn stop_job(&self, id: &str) {
        if let Some((_, stop, _)) = self.job.as_ref().filter(|j| j.0 == id) {
            stop.store(true, SeqCst);
        }
    }

    fn act(&mut self, app: &App, i: usize, action: i32) -> ytm_core::Result<()> {
        if action == 3 && app.get_page() == 4 {
            if let Some((id, _)) = self.lists.get(i) {
                self.lib.delete_playlist(*id)?;
                if self.open.as_ref().is_some_and(|o| o.0 == *id) {
                    self.open = None;
                    app.set_target("".into());
                }
            }
            return Ok(());
        }
        let Some(track) = self.shown.get(i) else { return Ok(()) };
        match (action, &self.open) {
            (3, _) if app.get_page() == 6 => {
                self.stop_job(&track.id);
                self.lib.remove_download(&track.id)?;
                ytm_download::remove(&self.dir, &track.id);
            }
            (4, _) => {
                let current = self.lib.downloads()?.into_iter().find(|d| d.track.id == track.id);
                match current.map(|d| d.state).as_deref() {
                    Some("queued") => {
                        self.stop_job(&track.id);
                        self.lib.set_download_state(&track.id, "paused")?;
                    }
                    Some("paused" | "error") => self.lib.set_download_state(&track.id, "queued")?,
                    _ => {}
                }
            }
            (5, _) => self.lib.queue_download(track, app.get_hq())?,
            (0, _) => self.lib.toggle_favorite(track)?,
            (1, Some((id, _))) => self.lib.add_to_playlist(*id, track)?,
            (2, _) => self.queue.push(track.clone()),
            (3, _) if app.get_page() == 1 => self.queue.remove(i),
            (3, Some((id, _))) => self.lib.remove_from_playlist(*id, &track.id)?,
            _ => {}
        }
        Ok(())
    }
}

fn apply_modes(app: &App, q: &Queue) {
    let (label, text) = match q.repeat {
        Repeat::Off => ("mati", "mati"),
        Repeat::All => ("semua", "semua"),
        Repeat::One => ("satu", "satu"),
    };
    app.set_shuffle_on(q.shuffle);
    app.set_repeat_label(label.into());
    app.set_modes(format!("Acak: {} · Ulang: {text}", if q.shuffle { "ya" } else { "tidak" }).into());
}

/// Mengambil cover kecil untuk baris yang tampil. Cache dibatasi 300 berkas.
fn thumbs(handle: &tokio::runtime::Handle, weak: &Weak<App>, dir: PathBuf, ids: Vec<(u8, usize, String)>, seq: &Arc<AtomicU64>) {
    let run = seq.fetch_add(1, SeqCst) + 1;
    if ids.is_empty() {
        return;
    }
    let (weak, seq) = (weak.clone(), seq.clone());
    handle.spawn_blocking(move || {
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        for (target, i, id) in ids.iter().take(70) {
            let (target, i) = (*target, *i);
            if seq.load(SeqCst) != run {
                return; // daftar sudah berganti
            }
            let path = dir.join(format!("{id}.jpg"));
            if !path.is_file() {
                let url = format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg");
                let Ok(bytes) = ureq::get(url).call().and_then(|mut r| r.body_mut().read_to_vec()) else { continue };
                if std::fs::write(&path, bytes).is_err() {
                    continue;
                }
            }
            let seq = seq.clone();
            ui(&weak, move |app| {
                if seq.load(SeqCst) != run {
                    return;
                }
                let model = match target {
                    1 => app.get_shelf_recent(),
                    2 => app.get_shelf_fav(),
                    _ => app.get_tracks(),
                };
                if let (Some(mut row), Ok(image)) = (model.row_data(i), slint::Image::load_from_path(&path)) {
                    row.thumb = image;
                    model.set_row_data(i, row);
                }
            });
        }
        prune(&dir, 300);
    });
}

/// Menghapus berkas terlama bila jumlahnya melebihi `max`.
fn prune(dir: &Path, max: usize) {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() > max {
        files.sort();
        for (_, path) in &files[..files.len() - max] {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Batas total unduhan; ini satu-satunya penyimpanan yang bisa membesar.
const DOWNLOAD_LIMIT: u64 = 2 << 30;

fn dir_size(dir: &Path) -> u64 {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

/// Di Android menjaga proses tetap hidup saat mengunduh; di desktop tidak berbuat apa-apa.
fn keep_alive(_on: bool) {
    #[cfg(target_os = "android")]
    let _ = ytm_bridge::call("keepalive", &[if _on { "1" } else { "0" }]);
}

/// Pencarian terakhir, ditampilkan saat kolom cari kosong.
type StreamCache = Arc<Mutex<std::collections::HashMap<String, (StreamInfo, std::time::Instant)>>>;

/// URL stream dipakai ulang selama 3 jam; URL YouTube kedaluwarsa sekitar 6 jam.
async fn cached_stream(src: &Arc<dyn MusicSource>, cache: &StreamCache, id: &str) -> ytm_core::Result<StreamInfo> {
    let hit = cache.lock().ok().and_then(|c| c.get(id).cloned());
    if let Some((info, at)) = hit
        && at.elapsed() < Duration::from_secs(3 * 3600)
    {
        return Ok(info);
    }
    let info = src.stream(id, true).await?;
    if let Ok(mut c) = cache.lock() {
        if c.len() > 20 {
            c.clear();
        }
        c.insert(id.to_string(), (info.clone(), std::time::Instant::now()));
    }
    Ok(info)
}

/// Warna latar pemutar yang berbeda untuk tiap lagu, seperti warna cover di YouTube Music.
fn tint_for(id: &str) -> slint::Color {
    let h = id.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(u32::from(b)));
    slint::Color::from_hsva((h % 360) as f32, 0.55, 0.30, 1.0)
}

fn looks_like_link(text: &str) -> bool {
    let t = text.trim();
    (t.starts_with("http://") || t.starts_with("https://")) && (t.contains("youtu.be") || t.contains("youtube.com"))
}

/// Mengubah pesan error teknis menjadi kalimat yang mudah dipahami.
fn friendly(raw: &str) -> String {
    let lower = raw.to_lowercase();
    let message = if lower.contains("403") || lower.contains("bad_http_status") || lower.contains("forbidden") {
        "Lagu ini sedang ditolak server. Coba lagi sebentar lagi."
    } else if lower.contains("tidak bisa dijalankan") || lower.contains("tidak ada di folder tools") {
        "Alat yt-dlp tidak ditemukan. Jalankan siapkan-dan-uji.bat."
    } else if lower.contains("terlalu lama") || lower.contains("timed out") || lower.contains("timeout") {
        "Koneksi terlalu lambat. Coba lagi."
    } else if lower.contains("dns") || lower.contains("network") || lower.contains("connection") || lower.contains("unreachable") {
        "Tidak ada koneksi internet."
    } else if lower.contains("unavailable") || lower.contains("not available") || lower.contains("private") {
        "Lagu ini tidak tersedia."
    } else {
        "Terjadi kesalahan."
    };
    let detail: String = raw.chars().take(90).collect();
    format!("{message} ({detail})")
}

/// Isi daftar antrean di layar pemutar (urutan putar) beserta lagu yang sedang aktif.
fn fill_queue(app: &App, q: &Queue) {
    let (tracks, at) = q.ordered();
    let rows: Vec<Row> = tracks
        .iter()
        .map(|t| Row { title: t.title.as_str().into(), detail: t.artist.as_str().into(), fav: false, thumb: Default::default() })
        .collect();
    app.set_queue_rows(ModelRc::new(VecModel::from(rows)));
    app.set_queue_index(if q.current().is_some() { at as i32 } else { -1 });
}

fn show_history(app: &App, lib: &ytm_db::Library) {
    let terms: Vec<SharedString> = lib.recent_searches(8).unwrap_or_default().into_iter().map(Into::into).collect();
    app.set_history_mode(true);
    app.set_suggestions(ModelRc::new(VecModel::from(terms)));
}

fn show_now(app: &App, t: &Track) {
    app.global::<Theme>().set_tint(tint_for(&t.id));
    app.set_now(format!("{} - {}", t.title, t.artist).into());
    app.set_now_title(t.title.as_str().into());
    app.set_now_artist(t.artist.as_str().into());
}

fn show_lyrics(app: &App, lines: Vec<LyricLine>, empty: &str) {
    let (mut text, mut times): (Vec<SharedString>, Vec<i32>) = lines
        .into_iter()
        .map(|l| (l.text.into(), l.time.map_or(-1, |t| t as i32)))
        .unzip();
    if text.is_empty() {
        text.push(empty.into());
        times.push(-1);
    }
    app.set_line(0);
    app.set_times(ModelRc::new(VecModel::from(times)));
    app.set_lyrics(ModelRc::new(VecModel::from(text)));
}

fn ui(weak: &Weak<App>, f: impl FnOnce(App) + Send + 'static) {
    // Gagal hanya bila jendela sudah ditutup.
    let _ = weak.upgrade_in_event_loop(f);
}

fn with<T>(
    player: &Mutex<ytm_player::PlayerHandle>,
    f: impl FnOnce(&mut ytm_player::PlayerHandle) -> ytm_core::Result<T>,
) -> ytm_core::Result<T> {
    let mut p = player.lock().map_err(|_| Error::Player("kunci rusak".into()))?;
    f(&mut p)
}

fn report(app: &App, result: ytm_core::Result<()>) {
    if let Err(e) = result {
        app.set_status(friendly(&e.to_string()).into());
    }
}

fn clock(secs: Option<u32>) -> String {
    secs.map_or_else(String::new, |s| format!("{}:{:02}", s / 60, s % 60))
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    let dir = app.internal_data_path();
    let (vm, activity) = (app.vm_as_ptr(), app.activity_as_ptr());
    if slint::android::init(app).is_err() {
        // Proses lama masih hidup: keluar supaya peluncuran berikutnya bersih.
        std::process::exit(0);
    }
    // SAFETY: kedua pointer berasal dari AndroidApp yang hidup selama android_main.
    let bridge = unsafe { ytm_bridge::init(vm.cast(), activity.cast()) };
    if let (Ok(()), Some(dir)) = (bridge, dir) {
        // Tidak ada konsol; logging ditambahkan di tahap 5.
        let _ = run(&dir);
        // Slint tidak bisa dimulai dua kali di proses yang sama. Bila activity
        // sampai dihancurkan, akhiri proses agar peluncuran berikutnya bersih.
        std::process::exit(0);
    }
}
