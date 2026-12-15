use suyan_core::*;
use std::{thread::sleep,time::{Duration,Instant}};
fn main(){
    let mut serial=0;
    let mut times=Vec::new();
    let id=(std::process::id() as u64)<<32|17;
    let options:Vec<_>=std::env::args().collect();
    if options.iter().any(|o|o=="--stop"){assert!(ipc::control(Action::Shutdown));return}
    if options.iter().any(|o|o=="--ping"){assert!(ipc::control(Action::Ping));return}
    for _ in 0..100 {if ipc::control(Action::Ping){break;} sleep(Duration::from_millis(50));}
    if options.iter().any(|o| o == "--check-expired-session") {
        // Start the matching test broker with the same isolated SUYAN_HOME.
        // Never run the normal probe's mode changes or commit learning data.
        assert!(std::env::var_os("SUYAN_HOME").is_some_and(|p| !p.is_empty()),
                "use an isolated SUYAN_HOME for the broker and probe");
        let mut call = |action| {
            serial += 1;
            ipc::call_checked(&Request { session: id, serial, action })
                .expect("test broker failed to reply")
        };
        let focus = || Action::Focus("plume-expired-session-test".into());
        let first = || Action::Input(Key::Char('n'));
        call(focus()).unwrap();
        // Blur removes the entry just like the idle sweep, with no 10 min sleep.
        call(Action::Blur).unwrap();
        assert!(matches!(call(first()), Err(ipc::ReplyError::UnknownSession)));
        call(focus()).unwrap();
        let frame = call(first()).unwrap();
        call(Action::Input(Key::Esc)).unwrap();
        call(Action::Blur).unwrap();
        assert!(frame.eaten && frame.commit.is_empty() && frame.preedit == "n");
        println!("Expired session rejected; first key accepted after re-focus.");
        return;
    }
    let mut request=|action|{
        serial+=1;
        let now=Instant::now();
        let req=Request{session:id,serial,action};
        let f=ipc::call(&req).unwrap_or_else(||panic!("no response to {req:?}"));
        if matches!(req.action,Action::Input(_)){times.push(now.elapsed().as_micros());}
        f
    };
    assert!(!request(Action::Focus("suyan-test-editor".into())).english);
    let mut f=Frame::default();
    for c in "nihao".chars(){f=request(Action::Input(Key::Char(c)));}
    assert_eq!(f.choices[0],"你好");println!("{:?}",f);
    if options.iter().any(|o|o=="--show"){
        request(Action::Show(Anchor{left:310,top:300,bottom:324,..Default::default()}));
        sleep(Duration::from_millis(3800));
    }
    assert_eq!(request(Action::Input(Key::Space)).commit,"你好");
    request(Action::Hide);
    assert!(request(Action::Input(Key::Shift)).english);
    request(Action::Blur);
    assert!(!request(Action::Focus("suyan-test-browser".into())).english);
    request(Action::Blur);
    assert!(request(Action::Focus("suyan-test-editor".into())).english);
    assert!(!request(Action::Input(Key::Shift)).english);
    for _ in 0..if options.iter().any(|o|o=="--stress"){1000}else{10}{
        request(Action::Blur);request(Action::Focus("suyan-test-editor".into()));
        for _ in 0..10{
            for c in "shurufa".chars(){request(Action::Input(Key::Char(c)));}
            assert_eq!(request(Action::Input(Key::Enter)).commit,"shurufa");
            request(Action::Input(Key::Char('a')));
            assert!(request(Action::Input(Key::Esc)).preedit.is_empty());
        }
    }
    request(Action::Blur);times.sort();
    println!("{} input requests, median {} us, P95 {} us, P99 {} us, max {} us",times.len(),times[times.len()/2],times[times.len()*95/100],times[times.len()*99/100],times.last().unwrap());
}
