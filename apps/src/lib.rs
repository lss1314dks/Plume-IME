#[cfg(any(feature = "gpui-popup", feature = "playground"))]
use gpui::{prelude::*,*};
use suyan_core::*;
mod candidate_layout;
pub use candidate_layout::CandidateLayout;
pub mod native;
pub mod broker;
pub mod perf;
#[cfg(feature = "native-popup")]
pub mod popup;

pub const FAMILY:&str="Microsoft YaHei UI";
pub const EMOJI_FAMILY:&str="Segoe UI Emoji";
pub const EMOJI_PANEL_WIDTH:f32=368.;
pub const EMOJI_PANEL_HEIGHT:f32=304.;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Colors{pub base:u32,pub panel:u32,pub fg:u32,pub dim:u32,pub border:u32,pub active:u32,pub accent:u32,pub hover:u32}
impl Colors {
    pub const DARK: Self = Self {
        base: 0x1e1e1e, panel: 0x292929, fg: 0xf5f5f5, dim: 0xababab,
        border: 0x404040, active: 0x293f54, accent: 0x8cc8ff, hover: 0x393939,
    };
    pub const LIGHT: Self = Self {
        base: 0xf4f5f6, panel: 0xfdfdfd, fg: 0x191919, dim: 0x676767,
        border: 0xe3e3e3, active: 0xe7f1fc, accent: 0x0067c0, hover: 0xeff0f1,
    };
    pub const fn for_dark(dark: bool) -> Self {
        if dark { Self::DARK } else { Self::LIGHT }
    }
    pub const fn resolve(theme: &Theme, system_dark: bool) -> Self {
        let dark = match theme {
            Theme::System => system_dark,
            Theme::Light => false,
            Theme::Dark => true,
        };
        Self::for_dark(dark)
    }
}
#[cfg(any(feature = "gpui-popup", feature = "playground"))]
pub fn palette(w:&Window,cfg:&Settings)->Colors{
    let system_dark = matches!(w.appearance(),WindowAppearance::Dark|WindowAppearance::VibrantDark);
    Colors::resolve(&cfg.theme, system_dark)
}
#[cfg(any(feature = "gpui-popup", feature = "playground"))]
pub fn measure_candidates(w:&Window, f:&Frame, sz:f32, bounds:(f32,f32))->CandidateLayout {
    let widths = f.choices.iter().map(|text|{
        let run = TextRun {
            len: text.len(), font: font(FAMILY), color: rgb(0).into(),
            background_color: None, underline: None, strikethrough: None,
        };
        f32::from(w.text_system().layout_line(text.clone(), px(sz), &[run], None).width)
    }).collect();
    CandidateLayout::fit(widths, sz, bounds)
}
#[cfg(any(feature = "gpui-popup", feature = "playground"))]
pub fn candidates(f:&Frame,sz:f32,c:Colors,layout:&CandidateLayout,click:impl Fn(usize,&mut Window,&mut App)+Clone+'static)->Div {
    let mut menu=div().flex().flex_col().gap(px(2.)).p(px(4.)).bg(rgb(c.panel))
        .border_1().border_color(rgb(c.border)).rounded(px(8.)).font_family(FAMILY).text_size(px(sz));
    for row in &layout.rows {
        let mut line=div().flex().flex_none().items_center().gap(px(2.));
        for i in row.clone() {
            let selected=f.selected==i;
            let cb=click.clone();
            line=line.child(div().id(("word",i)).flex().flex_none().items_center().gap(px(5.)).px(px(8.))
                .w(px(layout.cells[i])).h(px(sz+14.)).rounded(px(5.)).cursor_pointer()
                .when(selected,|b|b.bg(rgb(c.active)))
                .when(!selected,|b|b.hover(move |b|b.bg(rgb(c.hover))))
                .child(div().flex_none().w(px(10.)).font_family("Segoe UI").text_size(px(12.)).text_color(rgb(if selected{c.accent}else{c.dim})).child((i+1).to_string()))
                .child(div().min_w_0().text_color(rgb(c.fg)).truncate().child(f.choices[i].clone()))
                .on_mouse_down(MouseButton::Left,move|_,w,cx|cb(i,w,cx)));
        }
        menu=menu.child(line);
    }
    menu
}
#[cfg(any(feature = "gpui-popup", feature = "playground"))]
pub fn emoji_panel(
    panel:&EmojiPanel,
    c:Colors,
    on_pick:impl Fn(u16,&mut Window,&mut App)+Clone+'static,
    on_cmd:impl Fn(u16,&mut Window,&mut App)+Clone+'static,
)->Div{
    let searching=!panel.query.is_empty();
    let show_badges=searching
        &&!panel.query.starts_with('+')
        &&!panel.query.starts_with('-')
        &&!panel.query.chars().all(|ch|ch.is_ascii_digit());

    let mut header=div().h(px(26.)).flex().items_center().justify_between().px(px(4.))
        .child(
            div().flex().items_center().gap(px(4.)).min_w_0().overflow_hidden()
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(c.accent)).child(":"))
                .child(if searching{
                    div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(c.fg)).truncate().child(panel.query.clone())
                }else{
                    div().text_size(px(12.)).text_color(rgb(c.dim)).truncate().child("输入短码或拼音，如 smile / xiao")
                }),
        );
    if searching{
        header=header.child(div().flex_none().text_size(px(11.)).text_color(rgb(c.dim)).child(format!("{} 个",panel.total_matches)));
    }

    let mut tabs=div().h(px(24.)).flex().items_center().gap(px(2.));
    for (idx,cat) in panel.categories.iter().enumerate(){
        let active=!searching&&panel.category==idx;
        let cmd=on_cmd.clone();
        tabs=tabs.child(
            div().id(("etab",idx)).flex_1().h(px(22.)).flex().items_center().justify_center()
                .rounded(px(4.)).cursor_pointer().text_size(px(11.)).whitespace_nowrap()
                .when(active,|b|b.bg(rgb(c.active)).text_color(rgb(c.accent)).font_weight(FontWeight::SEMIBOLD))
                .when(!active,|b|b.text_color(rgb(c.dim)).when(searching,|b|b.opacity(0.65)).hover(move|b|b.bg(rgb(c.hover)).text_color(rgb(c.fg))))
                .child(*cat)
                .on_mouse_down(MouseButton::Left,move|_,w,cx|cmd(idx as u16,w,cx)),
        );
    }

    let wheel_cmd=on_cmd.clone();
    let mut grid=div().id("emoji-grid").h(px(188.)).flex().flex_col().gap(px(2.))
        .on_scroll(move|e,w,cx|{
            let dy=f32::from(e.delta.pixel_delta(px(20.)).y);
            if dy>0.{wheel_cmd(0x100,w,cx);}
            else if dy<0.{wheel_cmd(0x101,w,cx);}
        });

    if panel.items.is_empty(){
        grid=grid.items_center().justify_center().gap(px(4.))
            .child(div().text_size(px(13.)).text_color(rgb(c.fg)).child("未找到匹配的表情"))
            .child(div().text_size(px(11.)).text_color(rgb(c.dim)).child("按 Enter 输入原文，或按 Backspace 修改"));
    }else{
        for (r,chunk) in panel.items.chunks(EMOJI_COLS).enumerate(){
            let mut row=div().flex().items_center().gap(px(2.));
            for (col,cell) in chunk.iter().enumerate(){
                let idx=r*EMOJI_COLS+col;
                let selected=idx==panel.selected;
                let pick=on_pick.clone();
                let id=cell.id;
                let mut tile=div().id(("emoji",idx)).relative().w(px(42.)).h(px(36.))
                    .flex().items_center().justify_center().rounded(px(6.)).border_1().cursor_pointer()
                    .when(selected,|b|b.bg(rgb(c.active)).border_color(rgb(c.accent)))
                    .when(!selected,|b|b.border_color(rgba(0)).hover(move|b|b.bg(rgb(c.hover))))
                    .child(div().font_family(EMOJI_FAMILY).text_size(px(20.)).child(cell.glyph))
                    .on_mouse_down(MouseButton::Left,move|_,w,cx|pick(id,w,cx));
                if show_badges&&idx<9{
                    tile=tile.child(
                        div().absolute().top(px(1.)).left(px(3.)).font_family("Segoe UI")
                            .text_size(px(9.)).text_color(rgb(if selected{c.accent}else{c.dim}))
                            .child((idx+1).to_string()),
                    );
                }
                row=row.child(tile);
            }
            grid=grid.child(row);
        }
    }

    let left_status=if let Some(sel)=panel.items.get(panel.selected){
        let mut s=div().flex().items_center().gap(px(6.)).flex_1().min_w_0().overflow_hidden();
        if !sel.shortcode.is_empty(){
            s=s.child(div().text_size(px(11.)).text_color(rgb(c.accent)).whitespace_nowrap().child(format!(":{}:",sel.shortcode)));
        }
        s.child(div().text_size(px(11.)).text_color(rgb(c.dim)).truncate().child(sel.name))
    }else{
        div().flex_1().min_w_0().text_size(px(11.)).text_color(rgb(c.dim)).truncate().child(":: 冒号 · Tab 分类 · Esc 取消")
    };

    let prev_cmd=on_cmd.clone();
    let next_cmd=on_cmd;
    let footer=div().h(px(24.)).flex().items_center().justify_between().gap(px(8.)).px(px(4.))
        .child(left_status)
        .child(
            div().flex().items_center().gap(px(2.)).flex_none().text_size(px(11.)).text_color(rgb(c.dim))
                .child(
                    div().id("eprev").px(px(5.)).py(px(1.)).rounded(px(4.)).cursor_pointer()
                        .hover(move|b|b.bg(rgb(c.hover)).text_color(rgb(c.fg)))
                        .child("<")
                        .on_mouse_down(MouseButton::Left,move|_,w,cx|prev_cmd(0x100,w,cx)),
                )
                .child(div().px(px(3.)).font_family("Segoe UI").child(format!("{}/{}",panel.page+1,panel.total_pages.max(1))))
                .child(
                    div().id("enext").px(px(5.)).py(px(1.)).rounded(px(4.)).cursor_pointer()
                        .hover(move|b|b.bg(rgb(c.hover)).text_color(rgb(c.fg)))
                        .child(">")
                        .on_mouse_down(MouseButton::Left,move|_,w,cx|next_cmd(0x101,w,cx)),
                ),
        );

    div().w(px(EMOJI_PANEL_WIDTH)).h(px(EMOJI_PANEL_HEIGHT)).flex().flex_col().gap(px(8.)).p(px(8.))
        .bg(rgb(c.panel)).border_1().border_color(rgb(c.border)).rounded(px(8.))
        .font_family(FAMILY).text_color(rgb(c.fg))
        .child(header)
        .child(tabs)
        .child(grid)
        .child(footer)
}
#[cfg(any(feature = "gpui-popup", feature = "playground"))]
pub fn desktop<V:Render+'static>(name:&'static str,width:f32,height:f32,make:impl FnOnce(&mut Window,&mut App)->Entity<V>+'static){
    gpui_platform::application().run(move|cx|{
        cx.on_window_closed(|cx,_|cx.quit()).detach();
        let bounds=Bounds::centered(None,size(px(width),px(height)),cx);
        cx.open_window(WindowOptions{window_bounds:Some(WindowBounds::Windowed(bounds)),titlebar:Some(TitlebarOptions{title:Some(name.into()),..Default::default()}),is_resizable:false,..Default::default()},make).detach_and_log_err(cx);
        cx.activate(true);
    });
}

