# Modules

Everything Mochy can swap out lives in a module, a small folder with a `manifest.json` in it. There are two shelves for now:

| Shelf | What it does | In this folder |
|---|---|---|
| **Sources** | Where songs come from | `sources/youtube-music`, `sources/jiosaavn`, `sources/navidrome` |
| **Looks** | How all of Mochy looks and moves | `looks/mochy`, `looks/classic`, `looks/bento` |

You find them in **Settings > Modules**. Mochy, Classic and the three sources come with the app. Bento is a pack you add yourself, it's in [`packs/bento.mochypck`](packs/bento.mochypck): press **Choose a file** and pick it.

## Make your own look

The quick way, no terminal needed:

1. Open **Settings > Modules > Looks** and pick Mochy or Classic.
2. Press **Make my own copy**. Your copy goes on right away.
3. Press **Edit the stylesheet**, change something and save. Mochy follows in about a second.

When you like it, **Save as .mochypck** gives you one file to send to a friend.

A look is a stylesheet laid over Mochy's own ([`looks/mochy/look.css`](looks/mochy/look.css)), so you only write what you want different:

```css
app { --accent: #f2d14b }

card { transition: transform 0.25s ease }
card:hover { transform: translateY(-4px) }

@keyframes breathe {
    from { opacity: 0.8 }
    to { opacity: 1 }
}
hero-title { animation: breathe 3s ease-in-out infinite alternate }
```

It's the CSS you know, with Mochy's own parts instead of HTML tags.

### Parts

| Where | Parts |
|---|---|
| The window | `app`, `main`, `content`, `top-fade`, `back`, `toast` |
| The menu | `rail`, `rail-corner`, `rail-mark`, `rail-toggle`, `rail-nav`, `rail-list`, `rail-item`, `rail-name`, `rail-cover`, `rail-line`, `rail-profile` |
| The player | `bar`, `bar-group`, `bar-song`, `bar-cover`, `bar-words`, `bar-title`, `bar-artist`, `bar-button`, `bar-dot`, `bar-line`, `bar-seek`, `bar-fill`, `bar-time` |
| Queue and lyrics | `pane`, `pane-tab` |
| The big picture on Home | `hero`, `hero-shade`, `hero-words`, `hero-label`, `hero-title`, `hero-text`, `hero-button`, `hero-dots`, `hero-dot` |
| Shelves | `shelf`, `shelf-head`, `shelf-title`, `shelf-text`, `card`, `card-cover`, `card-title`, `card-text`, `card-play`, `tall-card`, `wide-card` |
| Pages | `page-title`, `page-text`, `chips`, `chip`, `button`, `field`, `tile`, `tile-title`, `tile-text`, `track`, `track-head`, `track-cover`, `track-number`, `track-title`, `track-text`, `collection`, `collection-cover`, `collection-title`, `collection-text` |

Put a state after a colon: `:hover`, `:active`, `:selected`, `:focus`, `:playing`, `:open`, `:empty`, `:disabled`, `:loading`. `app:open` means the menu is open, so `app:open rail { ... }` is the open menu.

### What you can write

- **Size and place:** `width`, `height`, `min-` and `max-` of both, `padding`, `margin`, `inset`, `top`, `right`, `bottom`, `left`, `gap`, `flex-direction`, `flex-grow`, `align-items`, `justify-content`, `position`, `display: none`
- **Paint:** `background` (a colour or a `linear-gradient`), `border`, `border-radius`, `box-shadow`, `opacity`, `backdrop-filter: blur() saturate()`
- **Words and icons:** `color`, `font-size`, `font-weight`, `letter-spacing`, `line-height`, `icon-size`, and `icon-weight` for how thick an icon's lines are
- **Movement:** `transform` with `scale` and `translate`, `transition`, `animation` and `@keyframes`
- **Numbers:** `px`, `%`, `vw`, `vh`, `calc()`, `min()`, `max()`, `clamp()` and your own `--variables`
- **Small windows:** `@media (max-width: 900px) { ... }`

Four things are Mochy's own:

- `position: docked` gives the menu, the player or the queue its own room instead of floating over the page.
- `content` on `rail` and `bar` picks the buttons and their order. The menu knows `mark`, `toggle`, `home`, `search`, `library`, `local`, `downloads`, `playlists`, `liked`, `new`, `settings` and `profile`, and a `/` starts a new group. The player knows `song`, `like`, `shuffle`, `previous`, `play`, `next`, `repeat`, `position`, `seek`, `duration`, `progress`, `lyrics`, `queue`, `volume`, `expand` and `nav`, where `/` starts a new group and a comma puts the rest on a line of its own.
- `tint: page` on `rail` and `top-fade` paints their gradient in the open page's own colour, and your stops only say how strong it is where.
- `layout: banner` on `hero` makes it a strip instead of filling the window.

When two rules want the same thing, the more exact one wins, and your look wins a tie against Mochy's.

### Options

Anything in `settings` shows up on your look's page, and in the stylesheet as a variable with the same name:

```json
{
  "id": "my-look",
  "name": "My look",
  "version": "1.0",
  "look": { "style": "look.css" },
  "settings": [
    { "key": "tint", "label": "Accent colour", "type": "color", "default": "#f2d14b" },
    { "key": "corners", "label": "Corners", "type": "range", "default": "12", "options": ["0", "24", "1"] },
    { "key": "covers", "label": "Cover shape", "type": "select", "default": "square", "options": ["square", "round"] }
  ]
}
```

```css
app { --accent: var(--tint) }
app[covers=round] card-cover { border-radius: 50% }
```

The types are `color`, `range` (least, most, step), `select`, `toggle`, `text` and `secret`.

> [!TIP]
> Big blurs and `backdrop-filter` are the expensive part. If your look feels heavy on an older computer, make those smaller first.

## Sources

Mochy asks your sources for each song from the top of the list down. The ones above YouTube Music go first, and the ones under it step in when YouTube can't play a song.

A source anyone can write is a small web service: a `manifest.json` with a `base` link and the `resources` it has (`search`, `stream`, `lyrics` or `metadata`). The [wiki](https://realidkroo.github.io/Mochy-Music/wiki/#modules-types) has the details, and the same modules work on Android. JioSaavn and Navidrome are built into the app instead, their folders here only hold their name, icon and options.

> [!NOTE]
> Apple Music, Monochrome and Spotify are sources on the phone only for now.

## Packs from a terminal

A `.mochypck` is one checked file with one or more modules in it. The app itself is the compiler:

```sh
mochy-native --pack init my-pack                  # a new pack with a small look in it
mochy-native --pack compile my-pack my.mochypck   # make the file, and hear about mistakes in the css
mochy-native --pack inspect my.mochypck           # what's in it
mochy-native --pack verify my.mochypck            # is it whole and unchanged
mochy-native --pack extract my.mochypck folder    # open it up again
```

After changing Bento, make its pack again:

```sh
mochy-native --pack compile modules/looks/bento modules/packs/bento.mochypck
```
