local _, ns = ...
local UI = {}
ns.UI = UI
local Skin = ns.Skin

-- Theme.lua came with this version. The game finds a new file only when it starts, so
-- after an update installed while it ran, a Reload UI loads this without it: say so, and
-- keep the rest of the addon from tripping over a window that wasn't built.
if not Skin then
    local said = false
    local function tell()
        if said then return end
        said = true
        print("|cff8f8fffT3 WoW|r was updated: restart WoW to load it (/reload isn't enough).")
    end
    setmetatable(UI, { __index = function() return function() end end })
    UI.Toggle, UI.ShowSettings = tell, tell
    tell()
    return
end

local format, floor = string.format, math.floor
local WIDTH, HEIGHT, LIST_WIDTH = 940, 580, 300
local MIN_WIDTH, MIN_HEIGHT, MAX_WIDTH, MAX_HEIGHT = 720, 420, 2400, 1600
local WORKING = { preparing = true, queued = true, starting = true, running = true }
-- A thread whose agent watches a pull request (its checks, its reviews) after its run ended:
-- T3's sidebar files it under Working as "Waiting", though there's no run to stop.
local function inWorking(status) return WORKING[status] or status == "watching" end
-- A run Stop can cancel: working, or waiting on something only T3 can answer (an approval,
-- a card), whose run goes on until it's answered. On UI: the file is out of locals.
function UI.Stoppable(status) return WORKING[status] == true or status == "approval" or status == "card" end
local STATUS = {
    preparing = { "Working", "60a5fa", "spinner" }, queued = { "Queued", "60a5fa", "spinner" }, starting = { "Working", "60a5fa", "spinner" },
    running = { "Working", "60a5fa", "spinner" }, completed = { "Finished", "40c040" }, failed = { "Failed", "ff4040" },
    -- As T3 says it: Input, in its indigo, with a question mark; "notice" is for a notification, where the one word says little.
    waiting = { "Input", "a5b4fc", "question", notice = "Awaiting input" }, approval = { "Approval", "fbbf24", "shield", notice = "Approve in T3" }, interrupted = { "Stopped", "a0a0a0" }, cancelled = { "Stopped", "a0a0a0" },
    -- A card only T3's own window can answer (a secret, a machine link): T3 says Input too.
    card = { "Input", "a5b4fc", "question", notice = "Answer in T3" },
    -- Something only you can do outside the thread, such as a sign-in, with no question: T3 0.1.17 says Needs you.
    action = { "Needs you", "a5b4fc", "user-exclamation" },
    idle = { "Idle", "a0a0a0" }, rolled_back = { "Rolled back", "a0a0a0" }, watching = { "Waiting", "ffd100" },
}
-- A linked pull request's state, in the colors GitHub gives them. Another state keeps the
-- text's own color.
local PullRequests = { STATE = { open = { "Open", "40c040" }, merged = { "Merged", "a371f7" }, closed = { "Closed", "ff4040" } } }
function PullRequests.Colored(number, state)
    local s = PullRequests.STATE[state]
    return s and format("|cff%s%s|r", s[2], number) or number
end

-- The game can't open a browser, so the companion does.
function PullRequests.Open(envId, threadId, pr)
    ns.Link.Send({ t = "pr", e = envId, id = threadId, u = pr.u })
    UI.Notice("Opening " .. pr.n .. " in your browser…")
end

function PullRequests.TextButton(parent)
    local b = CreateFrame("Button", nil, parent)
    b:SetHeight(16)
    b.label = b:CreateFontString(nil, "OVERLAY")
    b.label:SetFontObject(Skin.fonts.small)
    b.label:SetPoint("CENTER")
    return b
end

function PullRequests.Fit(b) b:SetWidth((b.label:GetStringWidth() or 0) + 2) end

-- A pull request's number, opening it when clicked. owner() says whose it is: machine, thread.
function PullRequests.NewLink(parent, owner)
    local link = PullRequests.TextButton(parent)
    link:SetScript("OnClick", function(self)
        local envId, threadId = owner()
        PullRequests.Open(envId, threadId, self.pr)
    end)
    link:SetScript("OnEnter", function(self)
        local state = PullRequests.STATE[self.pr.s]
        Skin.Tooltip:SetOwner(self, "ANCHOR_BOTTOM")
        Skin.Tooltip:AddLine(state and (self.pr.n .. " · " .. state[1]) or self.pr.n)
        if self.pr.u then Skin.Tooltip:AddLine("Click to open in your browser") end
        Skin.Tooltip:Show()
    end)
    link:SetScript("OnLeave", function() Skin.Tooltip:Hide() end)
    return link
end

function PullRequests.SetLink(link, pr)
    link.pr = pr
    link.label:SetText(PullRequests.Colored(pr.n, pr.s))
    link:SetEnabled(pr.u ~= nil)
    PullRequests.Fit(link)
end

-- The open thread's pull requests by number ("#12", or "!12" for a merge request), set as
-- its conversation is drawn: a message that names one shows it as a link (Mono).
PullRequests.inView = {}
function PullRequests.SetInView(prs)
    PullRequests.inView = {}
    for _, pr in ipairs(type(prs) == "table" and prs or {}) do
        if type(pr) == "table" and type(pr.n) == "string" then PullRequests.inView[pr.n] = pr end
    end
end

-- Where the open thread's next pull request is named in s from init on: its start, its end
-- and the pull request, or nil. A number counts on its own, not inside a word, a path or
-- a link (repo#12, a/b#12, &#12;, #12a), though right after a color code it does (bold).
function PullRequests.FindMention(s, init)
    if next(PullRequests.inView) == nil then return end
    local pos = init or 1
    while true do
        local a, b, number = s:find("([#!]%d+)", pos)
        if not a then return end
        local pr = PullRequests.inView[number]
        local before, after = s:sub(a - 1, a - 1), s:sub(b + 1, b + 1)
        local afterColor = a > 10 and s:sub(a - 10, a - 1):find("^|c%x%x%x%x%x%x%x%x$") ~= nil
        if pr and (afterColor or not before:find("[%w_/&#!]")) and not after:find("[%w_]") then return a, b, pr end
        pos = b + 1
    end
end

local inbox
-- { env = envId, id = threadId } or { new = true, env = envId, project = projectId or nil,
-- worktree = true to start it in a new worktree, and what you picked of pv, m (provider and
-- model), ef (effort) and rm (permissions), each nil for T3's default }.
-- Machines and projects are kept by id: their places in the lists change between updates.
local selected
local collapsed = { settled = true, snoozed = true }
local echo -- { id, text, sent, s } shown until the thread view catches up; sent: what went out
local notice
-- Commands whose outcome matters, by number, until the companion reports it (inbox.out):
-- { kind = "send" | "new" | "answer", text, at }. A failure puts the text back.
local awaiting = {}
-- The game's edit box holds a typed | as || (its escape for a literal pipe), and GetText
-- gives that back: a typed "a || b" reads as "a |||| b". What goes out is what was typed,
-- and text put back in a box is escaped again. On UI, not locals of their own: the file
-- has all of Lua's 200 locals in one chunk.
function UI.BoxText(box) return (box:GetText():gsub("||", "|")) end
function UI.SetBoxText(box, text) box:SetText((text:gsub("|", "||"))) end
local ANSWER_TIMEOUT = 45 -- an answer with no word back stops showing "Sending…"
-- The Stop under way, { env, id, s, at, taken }: its thread's Stop shows "Stopping…" until
-- the thread stops working, the companion says there was nothing to stop or T3 refused, or
-- STOP_TIMEOUT passes (taken: T3 accepted it, so the run is just slow to end).
local stopping
local STOP_TIMEOUT = 60

local function hexColor(hex)
    return tonumber(hex:sub(1, 2), 16) / 255, tonumber(hex:sub(3, 4), 16) / 255, tonumber(hex:sub(5, 6), 16) / 255
end

local function statusText(status)
    local s = STATUS[status] or { status or "?", "a0a0a0" }
    return format("|cff%s%s|r", s[2], s[1])
end

local function age(at)
    if not at or at == 0 then return "" end
    local d = math.max(0, time() - at)
    if d < 60 then return "now" end
    if d < 3600 then return floor(d / 60) .. "m" end
    if d < 86400 then return floor(d / 3600) .. "h" end
    return floor(d / 86400) .. "d"
end

local function env(index) return inbox and inbox.envs and inbox.envs[index] end

local function envIndexById(id)
    for index, e in ipairs(inbox and inbox.envs or {}) do
        if e.id == id then return index end
    end
end

local function envById(id) return env(envIndexById(id)) end

-- The machine id behind a list entry's machine index.
local function envIdOf(index)
    local e = env(index)
    return e and e.id
end

local function listedThread(envId, threadId)
    for _, t in ipairs(inbox and inbox.threads or {}) do
        if t.id == threadId and envIdOf(t.e) == envId then return t end
    end
end

-- The listed thread that is selected, if it is listed.
local function selectedThread()
    if not selected or selected.new then return nil end
    return listedThread(selected.env, selected.id)
end

local function isSelectedView(view)
    return view ~= nil and selected ~= nil and not selected.new and view.id == selected.id and envIdOf(view.e) == selected.env
end

-- The companion's setting "Commands from the game" (in Windows' tray menu, or the Mac's
-- menu bar; inbox.trust: "nonew" or "readonly"; an older companion leaves it out) limits
-- what the game may make T3 do. The
-- companion refuses those commands anyway: the window greys them out and says why.
local TRUST_NAME = { nonew = "No new threads", readonly = "Read-only" }
local CHANGES_T3 = { send = true, new = true, settle = true, unsettle = true, snooze = true, unsnooze = true, stop = true, answer = true, paste = true, model = true, script = true }
local BLOCKED_LEAD = {
    send = "Sending messages from the game is off", new = "Starting threads from the game is off",
    script = "Running scripts from the game is off",
    paste = "Pasting images from the game is off", model = "Changing the model from the game is off",
    answer = "Answering from the game is off", settle = "Settle is off", unsettle = "Unsettle is off", stop = "Stop is off",
    snooze = "Snooze is off", unsnooze = "Wake is off",
}
-- Where the companion's settings are, and how it's updated. On a Mac the companion is the
-- T3 WoW app, a T3 icon in the menu bar (no tray): its menu has the same "Commands from the
-- game", and Check for updates, then Update to <version>, installs a release there too.
-- On UI, not a local of its own: the file has all of Lua's 200 locals in one chunk.
UI.Companion = (IsMacClient and IsMacClient()) and {
    blocked = '%s: T3 WoW in the menu bar has "Commands from the game" set to %s.',
    trust = "%s: see Commands from the game under T3 WoW's menu bar icon",
    stalled = "Companion not answering: is T3 WoW running in the menu bar?",
    update = "update it from its menu bar icon",
    howToUpdate = "Click T3 WoW's T3 icon in the menu bar: Check for updates, then Update.",
    updateHint = " (click T3 WoW's icon in the menu bar: Check for updates)",
} or {
    blocked = '%s: the T3 WoW tray menu has "Commands from the game" set to %s.',
    trust = "%s: see Commands from the game in the T3 WoW tray menu",
    stalled = "Companion not answering: is T3 WoW running in the system tray?",
    update = "update it from its tray menu",
    howToUpdate = "Right-click T3 WoW in the system tray, by the clock: Check for updates, then Update.",
    updateHint = " (right-click T3 WoW in the system tray: Check for updates)",
}
local function blockedReason(kind)
    local view = inbox and inbox.view
    local target = isSelectedView(view) and view or selected
    if target and (kind == "send" or kind == "answer" or kind == "script" or kind == "paste" or kind == "model") then
        -- mv: the machine it moved to. Its row says so before its read arrives.
        local moved = target.mv or (selectedThread() or {}).mv
        if moved then return format("This thread continues on %s. This copy is read-only.", moved) end
        if target.ro then return "Read-only subagent. Message its parent thread." end
    end
    local trust = inbox and inbox.trust
    -- The companion follows only signed commands for anything that changes T3 (inbox.uns:
    -- this game's aren't, so it loaded no key, or an old one).
    if inbox and inbox.uns and CHANGES_T3[kind] then
        return format("%s until you restart WoW: T3 WoW loads the key that signs what it sends when the game starts.", BLOCKED_LEAD[kind])
    end
    if (trust == "readonly" and CHANGES_T3[kind]) or (trust == "nonew" and kind == "new") then
        return format(UI.Companion.blocked, BLOCKED_LEAD[kind], TRUST_NAME[trust])
    end
end

-- ---------------------------------------------------------------- frame

local frame = CreateFrame("Frame", "T3WoWFrame", UIParent)
frame:SetSize(WIDTH, HEIGHT)
frame:SetPoint("CENTER")
frame:SetFrameStrata("HIGH")
frame:SetMovable(true)
frame:EnableMouse(true)
frame:RegisterForDrag("LeftButton")
frame:SetScript("OnDragStart", frame.StartMoving)
frame:SetResizable(true)
if frame.SetResizeBounds then
    frame:SetResizeBounds(MIN_WIDTH, MIN_HEIGHT, MAX_WIDTH, MAX_HEIGHT)
else
    frame:SetMinResize(MIN_WIDTH, MIN_HEIGHT)
    frame:SetMaxResize(MAX_WIDTH, MAX_HEIGHT)
end

-- Size and position live in T3WoWDB.window, restored the first time the window opens.
local function saveLayout()
    if not T3WoWDB then return end
    local point, _, relativePoint, x, y = frame:GetPoint()
    T3WoWDB.window = { w = frame:GetWidth(), h = frame:GetHeight(), point = point, relativePoint = relativePoint, x = x, y = y }
end

local layoutRestored = false
local function restoreLayout()
    if layoutRestored or not T3WoWDB then return end
    layoutRestored = true
    local saved = T3WoWDB.window
    if not saved then return end
    frame:SetSize(math.max(MIN_WIDTH, saved.w or WIDTH), math.max(MIN_HEIGHT, saved.h or HEIGHT))
    if saved.point then
        frame:ClearAllPoints()
        frame:SetPoint(saved.point, UIParent, saved.relativePoint or saved.point, saved.x or 0, saved.y or 0)
    end
end

frame:SetScript("OnDragStop", function(self)
    self:StopMovingOrSizing()
    saveLayout()
end)
frame:SetClampedToScreen(true)
-- Sizes of the window's parts (one table: a file's main chunk may hold only 200 locals).
local SIZE = {
    title = 40, footer = 48, -- the title bar and the footer
    header = 58, -- a thread's title and status, above the conversation
    search = 36, -- the search box over the thread list, with its margins
    row = LIST_WIDTH - 26, -- a thread row's width
    bubbleX = 12, bubbleY = 8, -- the padding inside a message bubble
    card = 14, -- the padding inside the question's card
    settings = 300, -- the settings panel's width
    -- Where a labelled control (a dropdown, the slider) starts in Settings: past the widest
    -- label, "Stay on screen", which T3's Inter draws widest.
    field = 132,
    composer = 126, -- the message box and its row of selectors, with their margins
}
-- The window is drawn in the theme (Theme.lua): a panel with a title bar and a footer, the
-- thread list down the left.
Skin.Box(frame, { shape = "panel", fill = "bg", ring = "border", ringLayer = "BORDER", sub = -8 })
do
    local titleLine = Skin.Line(frame)
    titleLine:SetPoint("TOPLEFT", 1, -SIZE.title)
    titleLine:SetPoint("TOPRIGHT", -1, -SIZE.title)
    local footerLine = Skin.Line(frame)
    footerLine:SetPoint("BOTTOMLEFT", 1, SIZE.footer)
    footerLine:SetPoint("BOTTOMRIGHT", -1, SIZE.footer)
end
frame:Hide()
tinsert(UISpecialFrames, "T3WoWFrame")

-- Escape closes a popup over the window and leaves the window open. The game hides every
-- frame in UISpecialFrames at once, and listing a frame in UIMenus doesn't help: 1.60's
-- Escape goes on to UISpecialFrames after hiding it. So while it shows, a popup holds the
-- window's place in that list. Only one shows at a time: each covers the screen with a
-- click catcher. Call this after setting the popup's OnHide, on a popup that starts hidden.
local function popupTakesEscape(popup)
    local name = popup:GetName()
    -- In place, as the game may be going through the list when a popup hides.
    local function swap(from, to)
        for i, listed in ipairs(UISpecialFrames) do
            if listed == from then
                UISpecialFrames[i] = to
                return
            end
        end
    end
    local onHide = popup:GetScript("OnHide")
    popup:SetScript("OnShow", function() swap("T3WoWFrame", name) end)
    popup:SetScript("OnHide", function(self)
        swap(name, "T3WoWFrame")
        if onHide then onHide(self) end
    end)
end

local title = frame:CreateFontString(nil, "OVERLAY")
title:SetFontObject(Skin.fonts.title)
title:SetPoint("LEFT", frame, "TOPLEFT", 14, -SIZE.title / 2)
title:SetText("T3 WoW")

local close = Skin.CloseButton(frame, function() frame:Hide() end)
close:SetPoint("TOPRIGHT", -8, -8)

-- The link's state, in a pill beside the title: a dot in its color, and what it is.
local connectionPill = Skin.Box(frame, { shape = "pill", fill = "card", ring = "border", height = 20, free = true, layer = "ARTWORK" })
connectionPill:SetPoint("LEFT", title, "RIGHT", 12, 0)
connectionPill.proxy:SetHeight(20)
local connectionDot = Skin.Box(frame, { shape = "pill", fill = "dim", height = 6, free = true, layer = "ARTWORK", sub = 2 })
connectionDot:SetPoint("LEFT", connectionPill.proxy, "LEFT", 8, 0)
connectionDot.proxy:SetSize(6, 6)
local connection = frame:CreateFontString(nil, "OVERLAY")
connection:SetFontObject(Skin.fonts.muted)
connection:SetPoint("LEFT", connectionPill.proxy, "LEFT", 20, 0)
connection:SetJustifyH("LEFT")
connection:SetWordWrap(false)
-- Hovering the pill shows the link's state in full (UI.StatusLines); while it says to
-- Reload UI, a click on it does (hit.reloads: renderStatus). It sits on the pill's table:
-- the main chunk is near its 200 locals. Dragging it still moves the window.
connectionPill.hit = CreateFrame("Button", nil, frame)
do
    local hit = connectionPill.hit
    hit:SetAllPoints(connectionPill.proxy)
    hit:RegisterForClicks("LeftButtonUp")
    hit:RegisterForDrag("LeftButton")
    hit:SetScript("OnClick", function(self) if self.reloads then ReloadUI() end end)
    hit:SetScript("OnDragStart", function() frame:StartMoving() end)
    hit:SetScript("OnDragStop", function() frame:GetScript("OnDragStop")(frame) end)
    hit:SetScript("OnEnter", function(self)
        Skin.Tooltip:SetOwner(self, "ANCHOR_BOTTOM")
        for _, line in ipairs(UI.StatusLines()) do Skin.Tooltip:AddLine(line) end
        Skin.Tooltip:Show()
    end)
    hit:SetScript("OnLeave", function() Skin.Tooltip:Hide() end)
end

local function makeScroll(parent, width)
    local scroll = CreateFrame("ScrollFrame", nil, parent, "UIPanelScrollFrameTemplate")
    local child = CreateFrame("Frame", nil, scroll)
    child:SetSize(width, 1)
    scroll:SetScrollChild(child)
    Skin.ScrollBar(scroll)
    return scroll, child
end

-- variant: "secondary" (the default), "primary" or "ghost" (Skin.Button).
local function button(parent, text, width, onClick, variant)
    local b = Skin.Button(CreateFrame("Button", nil, parent), variant)
    b:SetSize(width, 28)
    b:SetText(text)
    b:SetScript("OnClick", onClick)
    return b
end

-- A square button with an icon, named by its tooltip. A game started before the icon's file
-- shipped shows the short word instead; asked each time it shows, as the game can take a
-- while to say.
function UI.IconButton(parent, glyph, tip, short, onClick)
    local b = CreateFrame("Button", nil, parent)
    b:SetSize(28, 28)
    b.tip = tip
    b.glyph = Skin.Glyph(b, glyph, 16, "muted", "OVERLAY")
    b.glyph:SetPoint("CENTER")
    b.short = b:CreateFontString(nil, "OVERLAY")
    b.short:SetFontObject(Skin.fonts.small)
    b.short:SetPoint("CENTER")
    b.short:SetText(short)
    b.short:Hide()
    b:SetScript("OnClick", onClick)
    b:SetScript("OnShow", function(self)
        local drawn = UI.GlyphKnown(self.glyph)
        self.glyph:SetShown(drawn)
        self.short:SetShown(not drawn)
    end)
    b:SetScript("OnEnter", function(self)
        Skin.Tooltip:SetOwner(self, "ANCHOR_TOP")
        Skin.Tooltip:AddLine(self.tip)
        Skin.Tooltip:Show()
    end)
    b:SetScript("OnLeave", function() Skin.Tooltip:Hide() end)
    Skin.Hover(b)
    return b
end

-- A dropdown: click it to open a list, pick one. Every dropdown is built here, so a reskin
-- restyles them in one place. menu.entries() returns the list, asked again each time it
-- opens: { text, value } entries can be picked (menu.pick(value), and menu.isSelected(value)
-- checks one), { text, note = true } lines can't (an empty list's note, a group's name), and
-- { separator = true } is a line between entries. The widget's SetLabel(text) sets what it
-- shows closed; menu.above opens the list over it.
-- The list is the addon's own, drawn in the theme: Blizzard's menus draw their own art,
-- shared with every other addon, and UIDropDownMenu can taint the game's menus. One list
-- serves every dropdown and opens under the one clicked; past 15 rows it scrolls.
local dropdown
do
    local ROWS, ROW_HEIGHT, SEPARATOR_HEIGHT, PAD = 15, 20, 9, 4
    local list = CreateFrame("Frame", "T3WoWDropdownList", UIParent)
    list:SetFrameStrata("FULLSCREEN_DIALOG")
    list:SetFrameLevel(20)
    list:SetClampedToScreen(true)
    list:EnableMouse(true)
    list:Hide()
    Skin.Box(list, { shape = "control", fill = "card", ring = "border", ringLayer = "BORDER" })
    local scroll, child = makeScroll(list, 100)
    scroll:SetPoint("TOPLEFT", PAD, -PAD)
    -- A click anywhere else closes it, as the game's menus do.
    local catcher = CreateFrame("Button", nil, UIParent)
    catcher:SetFrameStrata("FULLSCREEN_DIALOG")
    catcher:SetFrameLevel(10)
    catcher:SetAllPoints(UIParent)
    catcher:RegisterForClicks("AnyUp")
    catcher:SetScript("OnClick", function() list:Hide() end)
    catcher:Hide()

    local rows, owner = {}, nil
    list.rows = rows
    list:SetScript("OnHide", function()
        catcher:Hide()
        owner = nil
    end)
    popupTakesEscape(list)

    local function row(index)
        local r = rows[index]
        if r then return r end
        r = CreateFrame("Button", nil, child)
        r:SetHeight(ROW_HEIGHT)
        local fs = r:CreateFontString(nil, "OVERLAY")
        fs:SetFontObject(Skin.fonts.text)
        fs:SetPoint("LEFT", 24, 0)
        fs:SetPoint("RIGHT", -8, 0)
        fs:SetJustifyH("LEFT")
        fs:SetWordWrap(false)
        r:SetFontString(fs)
        r:SetNormalFontObject(Skin.fonts.text)
        r:SetHighlightFontObject(Skin.fonts.text)
        r:SetDisabledFontObject(Skin.fonts.small)
        r.check = Skin.Glyph(r, "check", 14, "accent", "OVERLAY")
        r.check:SetPoint("LEFT", 6, 0)
        r.line = Skin.Line(r)
        r.line:SetHeight(1)
        r.line:SetPoint("LEFT", 6, 0)
        r.line:SetPoint("RIGHT", -6, 0)
        r:SetScript("OnClick", function(self)
            local menu, value = owner and owner.menu, self.entry and self.entry.value
            list:Hide()
            if menu then menu.pick(value) end
        end)
        Skin.Hover(r)
        rows[index] = r
        return r
    end

    local function open(dd)
        owner = dd
        local entries = dd.menu.entries()
        local width, y, shownHeight = dd:GetWidth() or 0, 0, 0
        for index, entry in ipairs(entries) do
            local r = row(index)
            local line = entry.separator == true
            r.entry = entry
            r:SetText(entry.text or "")
            r.checked = not (entry.note or line) and dd.menu.isSelected(entry.value) and true or false
            r.check:SetShown(r.checked)
            r.line:SetShown(line)
            r:SetEnabled(not (entry.note or line))
            r:SetHeight(line and SEPARATOR_HEIGHT or ROW_HEIGHT)
            r:ClearAllPoints()
            r:SetPoint("TOPLEFT", child, "TOPLEFT", 0, -y)
            r:SetPoint("TOPRIGHT", child, "TOPRIGHT", 0, -y)
            r:Show()
            y = y + (line and SEPARATOR_HEIGHT or ROW_HEIGHT)
            if index <= ROWS then shownHeight = y end
            -- A list filled in after opening must grow past the width of its loading row.
            local label = r:GetFontString()
            width = math.max(width, (label.GetUnboundedStringWidth and label:GetUnboundedStringWidth() or label:GetStringWidth() or 0) + 36)
        end
        for index = #entries + 1, #rows do rows[index]:Hide() end
        local scrolls = #entries > ROWS
        list.scrollHeight = scrolls and shownHeight or false
        local bar = scroll.ScrollBar
        if type(bar) == "table" and bar.SetShown then bar:SetShown(scrolls) end
        child:SetSize(width, math.max(1, y))
        -- Room on the right for the scroll bar, which sits just outside the scroll frame.
        scroll:SetPoint("BOTTOMRIGHT", list, "BOTTOMRIGHT", -PAD - (scrolls and 12 or 0), PAD)
        list:SetSize(width + 2 * PAD + (scrolls and 12 or 0), math.max(ROW_HEIGHT, shownHeight) + 2 * PAD)
        scroll:SetVerticalScroll(0)
        list:ClearAllPoints()
        if dd.menu.above then
            list:SetPoint("BOTTOMLEFT", dd, "TOPLEFT", 0, 2)
        elseif dd.menu.alignRight then
            list:SetPoint("TOPRIGHT", dd, "BOTTOMRIGHT", 0, -2)
        else
            list:SetPoint("TOPLEFT", dd, "BOTTOMLEFT", 0, -2)
        end
        catcher:Show()
        list:Show()
    end

    -- The same list, opened from any other button.
    function UI.OpenMenu(anchor, menu)
        anchor.menu = menu
        open(anchor)
    end

    -- Closes the list if it was opened from anchor.
    function UI.CloseMenu(anchor)
        if owner == anchor then list:Hide() end
    end

    function UI.RefreshMenu(anchor)
        if owner == anchor then open(anchor) end
    end

    function dropdown(parent, name, width, menu)
        local dd = CreateFrame("Button", name, parent)
        dd:SetSize(width, 26)
        dd.menu = menu
        Skin.Box(dd, { shape = "control", fill = "input", ring = "border" })
        local chevron = Skin.Glyph(dd, "chevron", 14, "muted", "OVERLAY")
        chevron:SetPoint("RIGHT", -8, 0)
        dd.label = dd:CreateFontString(nil, "OVERLAY")
        dd.label:SetFontObject(Skin.fonts.text)
        dd.label:SetPoint("LEFT", 9, 0)
        dd.label:SetPoint("RIGHT", chevron, "LEFT", -4, 0)
        dd.label:SetJustifyH("LEFT")
        dd.label:SetWordWrap(false)
        dd:SetScript("OnClick", function(self)
            if owner == self and list:IsShown() then list:Hide() else open(self) end
        end)
        dd:SetScript("OnHide", function(self) if owner == self then list:Hide() end end)
        Skin.Hover(dd)
        -- An open list stays as it is under the cursor; it's asked for again next time.
        function dd:SetLabel(text)
            self.text = text
            self.label:SetText(text)
        end
        return dd
    end
end

-- ---------------------------------------------------------------- thread list

-- The list sits on its own panel down the left, divided from the conversation by a line.
do
    local listPanel = Skin.Box(frame, { shape = "panel", fill = "panel", free = true, sub = -7 })
    listPanel:SetPoint("TOPLEFT", frame, "TOPLEFT", 1, -SIZE.title - 1)
    listPanel:SetPoint("BOTTOMRIGHT", frame, "BOTTOMLEFT", LIST_WIDTH, SIZE.footer + 1)
    local listLine = Skin.Line(frame)
    listLine.vertical = true
    listLine:SetPoint("TOPLEFT", frame, "TOPLEFT", LIST_WIDTH, -SIZE.title)
    listLine:SetPoint("BOTTOMLEFT", frame, "BOTTOMLEFT", LIST_WIDTH, SIZE.footer)
end

-- Pinned and Open run down from under the search box. Working, Snoozed and Settled are docked at the
-- bottom, as in T3's sidebar: opening one pushes the dock up into the list. Each scrolls on
-- its own, so the dock stays in reach however long Open is.
local listScroll, listChild = makeScroll(frame, SIZE.row)
local List = { headers = {}, openHeight = 0, dockHeight = 0 }
List.dock, List.dockChild = makeScroll(frame, SIZE.row)
List.dock:SetPoint("BOTTOMLEFT", 8, SIZE.footer + 6)
List.dock:SetSize(SIZE.row, 1)
listScroll:SetPoint("TOPLEFT", 8, -SIZE.title - SIZE.search - 6)
listScroll:SetPoint("BOTTOMLEFT", List.dock, "TOPLEFT", 0, 4)
listScroll:SetWidth(SIZE.row)

-- The dock is as tall as its groups, up to what Open leaves; when both want more than half
-- the list, each gets half. A scroll bar shows only when there's something to scroll.
function List.FitDock()
    local room = frame:GetHeight() - SIZE.title - SIZE.search - SIZE.footer - 16
    local height = math.max(math.min(List.dockHeight, math.max(room / 2, room - List.openHeight)), 1)
    List.dock:SetHeight(height)
    local function showBar(scroll, scrolls)
        local bar = scroll.ScrollBar
        if type(bar) == "table" and bar.SetShown then bar:SetShown(scrolls) end
    end
    showBar(List.dock, List.dockHeight > height)
    showBar(listScroll, List.openHeight > room - height)
end

local rows = {}
local search -- the search box over the list (built after renderList)

-- Compact (a setting): one line per thread, its machine and project in the tooltip.
local function compactList() return T3WoWDB ~= nil and T3WoWDB.settings ~= nil and T3WoWDB.settings.compact == true end

-- Statuses with nothing to say on a row: as in T3, it shows the thread's age instead.
UI.AtRest = { completed = true, idle = true, interrupted = true, cancelled = true, rolled_back = true }

-- The game finds a new file only when it starts: a game started before this version shows
-- no icon rather than a square. Asked each time, as the answer can come a while after SetTexture.
function UI.GlyphKnown(glyph)
    local file = not glyph.GetTextureFilePath or glyph:GetTextureFilePath()
    return file ~= nil and file ~= ""
end

-- Headers and rows are reused by position, so one can move between the list and the dock.
local function header(index, parent)
    local h = List.headers[index]
    if h and h:GetParent() ~= parent then h:SetParent(parent) end
    if not h then
        h = CreateFrame("Button", nil, parent)
        h:SetSize(SIZE.row, 26)
        h.chevron = Skin.Glyph(h, "chevron", 12, "label")
        h.chevron:SetPoint("LEFT", 4, 0)
        -- A named group's icon (T3 0.1.17), as the game icon the companion picked for it.
        h.icon = h:CreateTexture(nil, "ARTWORK")
        h.icon:SetSize(14, 14)
        h.icon:SetPoint("LEFT", 20, 0)
        h.icon:SetTexCoord(0.08, 0.92, 0.08, 0.92)
        h.text = h:CreateFontString(nil, "OVERLAY")
        h.text:SetFontObject(Skin.fonts.label)
        h.count = h:CreateFontString(nil, "OVERLAY")
        h.count:SetFontObject(Skin.fonts.label)
        h.count:SetPoint("RIGHT", -8, 0)
        h.text:SetPoint("RIGHT", h.count, "LEFT", -6, 0)
        h.text:SetJustifyH("LEFT")
        h.text:SetWordWrap(false)
        List.headers[index] = h
    end
    return h
end

local function rowTooltip(self)
    local t = self.thread
    if not t or not compactList() then return end
    local e = env(t.e)
    Skin.Tooltip:SetOwner(self, "ANCHOR_RIGHT")
    Skin.Tooltip:AddLine(t.t ~= "" and t.t or "Untitled")
    Skin.Tooltip:AddLine(format("%s%s", e and e.name or "?", t.p ~= "" and (" · " .. t.p) or ""))
    Skin.Tooltip:AddLine(statusText(t.s))
    Skin.Tooltip:Show()
end

local function row(index, parent)
    local r = rows[index]
    if r and r:GetParent() ~= parent then r:SetParent(parent) end
    if not r then
        r = CreateFrame("Button", nil, parent)
        r:SetSize(SIZE.row, 44)
        r.box = Skin.Box(r, { shape = "control", fill = false, ring = false })
        r.project = r:CreateFontString(nil, "OVERLAY")
        r.project:SetFontObject(Skin.fonts.rowMeta)
        r.project:SetJustifyH("LEFT")
        r.project:SetWordWrap(false)
        r.title = r:CreateFontString(nil, "OVERLAY")
        r.title:SetFontObject(Skin.fonts.strong)
        r.title:SetJustifyH("LEFT")
        r.title:SetWordWrap(false)
        r.sub = r:CreateFontString(nil, "OVERLAY")
        r.sub:SetFontObject(Skin.fonts.rowMeta)
        r.sub:SetJustifyH("LEFT")
        r.sub:SetWordWrap(false)
        r.status = Skin.Pill(r)
        r.dot = Skin.Box(r, { shape = "pill", fill = "dim", height = 6, free = true, layer = "ARTWORK" })
        r.dot.proxy:SetSize(6, 6)
        r.age = r:CreateFontString(nil, "OVERLAY")
        r.age:SetFontObject(Skin.fonts.small)
        r.prLink = PullRequests.NewLink(r, function() return envIdOf(r.thread.e), r.thread.id end)
        r.prMore = PullRequests.TextButton(r)
        r.prMore:SetScript("OnEnter", function(self) PullRequests.ShowAll(self, r.thread) end)
        r:SetScript("OnClick", function(self) UI.Select(self.thread) end)
        r:SetScript("OnEnter", function(self)
            rowTooltip(self)
            UI.RowActions.Hover(self)
        end)
        r:SetScript("OnLeave", function(self)
            Skin.Tooltip:Hide()
            UI.RowActions.Hover(self)
        end)
        r.hoverBox = Skin.Hover(r)
        UI.RowActions.Build(r)
        rows[index] = r
    end
    return r
end

-- Comfortable, as in T3: the project, the title, then the machine with the linked pull
-- request across from it. A thread with no project has no first line. Top right is one
-- place: the status while there's something to say (T3 shows no status for a thread at
-- rest), else the age, and Settle and Snooze while the pointer is on the row.
-- Compact: a status dot, the title, the pull request and the age on one line.
local function layoutRow(r, compact, hasPr, hasMore)
    r.isCompact, r.hasPr, r.hasMore = compact, hasPr, hasMore
    local hasProject = not compact and (r.thread.p or "") ~= ""
    local rowStatus = UI.RowStatus(r.thread)
    local showStatus = not compact and (not UI.AtRest[r.thread.s] or rowStatus == UI.DONE or rowStatus == UI.WOKE)
    r.project:ClearAllPoints()
    r.title:ClearAllPoints()
    r.sub:ClearAllPoints()
    r.age:ClearAllPoints()
    r.actions:ClearAllPoints()
    r.status:ClearAllPoints()
    r.dot:ClearAllPoints()
    r.prLink:ClearAllPoints()
    r.prMore:ClearAllPoints()
    local slot = (r.hovering and r.actions) or (showStatus and r.status.box.proxy) or r.age
    r.prLink:SetShown(hasPr)
    r.prMore:SetShown(hasMore)
    local leftmostPr = (hasPr and r.prLink) or (hasMore and r.prMore) or nil
    if compact then
        r.prMore:SetPoint("RIGHT", slot, "LEFT", -6, 0)
        r.prLink:SetPoint("RIGHT", hasMore and r.prMore or slot, "LEFT", hasMore and -2 or -6, 0)
        r.dot:SetPoint("LEFT", r, "LEFT", 9, 0)
        r.title:SetPoint("LEFT", 22, 0)
        r.title:SetPoint("RIGHT", leftmostPr or slot, "LEFT", -6, 0)
        r.age:SetPoint("RIGHT", -8, 0)
        r.actions:SetPoint("RIGHT", -5, 0)
    else
        r.status:SetPoint("TOPRIGHT", r, "TOPRIGHT", -8, -5)
        r.age:SetPoint("TOPRIGHT", -8, -7)
        r.actions:SetPoint("TOPRIGHT", -5, -4)
        local firstLine = hasProject and r.project or r.title
        firstLine:SetPoint("TOPLEFT", 10, -7)
        firstLine:SetPoint("RIGHT", slot, "LEFT", -6, 0)
        if hasProject then
            r.title:SetPoint("TOPLEFT", 10, -23)
            r.title:SetPoint("TOPRIGHT", -8, -23)
        end
        r.prMore:SetPoint("BOTTOMRIGHT", -8, 4)
        if hasMore then r.prLink:SetPoint("RIGHT", r.prMore, "LEFT", -2, 0) else r.prLink:SetPoint("BOTTOMRIGHT", -8, 4) end
        r.sub:SetPoint("BOTTOMLEFT", 10, 7)
        if leftmostPr then r.sub:SetPoint("RIGHT", leftmostPr, "LEFT", -6, 0) else r.sub:SetPoint("BOTTOMRIGHT", -8, 7) end
    end
    r.project:SetShown(hasProject)
    r.sub:SetShown(not compact)
    r.status:SetShown(showStatus and not r.hovering)
    r.dot:SetShown(compact)
    r.age:SetShown(not showStatus and not r.hovering)
    r.actions:SetShown(r.hovering)
end

-- Settle and Snooze on a row, as in T3's sidebar. Snooze offers T3's snooze presets and
-- Custom… for a typed time; T3 takes a time, which the companion works out, since the game's
-- clock may not be the PC's. On a snoozed thread the clock wakes it. A settled thread has
-- only Unsettle. As in T3 0.1.8, a thread waiting on a question can be snoozed (the question
-- stays open; a newer one wakes it), but one waiting on an approval, or on a turn still
-- starting, has only Settle. As in T3 0.1.17, on a Woke thread the clock is Woke's blue alarm,
-- and its menu leads with Dismiss: the game's own Woke, as T3's tools don't carry T3's.
do
    local Actions = {}
    UI.RowActions = Actions
    -- What an older companion, which lists no presets (inbox.snz), is asked for.
    local SNOOZE_FOR = { { "1 hour", 60 }, { "4 hours", 240 }, { "1 day", 1440 }, { "1 week", 10080 } }
    local CUSTOM, DISMISS = "custom", "dismiss"
    Actions.UNSNOOZABLE = { approval = true, preparing = true, queued = true, starting = true }

    local function command(kind, t, extra)
        local blocked = blockedReason(kind)
        if blocked then return UI.Notice(blocked) end
        local sent = { t = kind, e = envIdOf(t.e), id = t.id }
        for key, value in pairs(extra or {}) do sent[key] = value end
        ns.Link.Send(sent)
    end

    -- Custom…: a time typed into a small box over the list ("45m", "5pm", "fri 3pm"), which
    -- the companion reads on the PC's clock. One it can't read, or one that has passed,
    -- comes back saying why, and what was typed stays in the box.
    local HINT = "45m, 2h, 3d, 5pm, tomorrow 9am or fri 3pm"
    local box = CreateFrame("Frame", "T3WoWSnoozeBox", frame)
    Actions.snoozeBox = box
    box:SetPoint("TOPLEFT", frame, "TOPLEFT", 8, -SIZE.title - 40)
    box:SetWidth(LIST_WIDTH - 16)
    box:SetFrameStrata("DIALOG")
    box:EnableMouse(true)
    box:Hide()
    Skin.Box(box, { shape = "panel", fill = "card", ring = "focus" })
    box.title = box:CreateFontString(nil, "OVERLAY")
    box.title:SetFontObject(Skin.fonts.text)
    box.title:SetPoint("TOPLEFT", 10, -10)
    box.title:SetPoint("RIGHT", -28, 0)
    box.title:SetJustifyH("LEFT")
    box.title:SetWordWrap(false)
    Skin.CloseButton(box, function() box:Hide() end):SetPoint("TOPRIGHT", -4, -4)
    -- Named: the message box is the window's only unnamed edit box.
    local edit = CreateFrame("EditBox", "T3WoWSnoozeTime", box)
    box.edit = edit
    edit:SetPoint("TOPLEFT", 10, -32)
    edit:SetPoint("RIGHT", -10, 0)
    edit:SetHeight(24)
    edit:SetAutoFocus(false)
    edit:SetMaxLetters(60)
    edit:SetFontObject(Skin.fonts.text)
    edit:SetTextInsets(8, 8, 0, 0)
    edit.box = Skin.Box(edit, { shape = "control", fill = "input", ring = "border" })
    box.message = box:CreateFontString(nil, "OVERLAY")
    box.message:SetFontObject(Skin.fonts.small)
    box.message:SetPoint("TOPLEFT", edit, "BOTTOMLEFT", 0, -6)
    box.message:SetPoint("RIGHT", -10, 0)
    box.message:SetJustifyH("LEFT")
    box.message:SetWordWrap(true)

    local function say(text, refused)
        box.message:SetText(refused and format("|cffff4040%s|r", text) or text)
        box:SetHeight(32 + 24 + 6 + math.max(12, box.message:GetStringHeight() or 0) + 10)
    end

    box:SetScript("OnHide", function()
        edit:ClearFocus()
        box.waiting = nil
    end)
    popupTakesEscape(box)

    function Actions.OpenSnoozeBox(t)
        box.thread, box.waiting = t, nil
        box.title:SetText(format("Snooze \"%s\" until", t.t or "this thread"))
        edit:SetText("")
        say(HINT)
        box:Show()
        edit:SetFocus()
    end

    local function submit()
        local t = box.thread
        if not t then return box:Hide() end
        local text = UI.BoxText(edit):gsub("^%s+", ""):gsub("%s+$", "")
        if text == "" then return say("Type when it comes back: " .. HINT, true) end
        local blocked = blockedReason("snooze")
        if blocked then return say(blocked, true) end
        local s = ns.Link.Send({ t = "snooze", e = envIdOf(t.e), id = t.id, at = text })
        awaiting[s] = { kind = "snoozeAt", at = GetTime() }
        box.waiting = s
        say("Snoozing…")
    end
    edit:SetScript("OnEnterPressed", submit)
    edit:SetScript("OnEscapePressed", function() box:Hide() end)
    edit:SetScript("OnEditFocusGained", function(self) self.box:SetColors(nil, "focus") end)
    edit:SetScript("OnEditFocusLost", function(self) self.box:SetColors(nil, "border") end)

    -- What the companion said about a typed time: through, the box closes (the bottom line
    -- says until when); refused, it says why and keeps what was typed.
    function Actions.SnoozeOutcome(o)
        if o.s ~= box.waiting then return end
        box.waiting = nil
        if o.ok then return box:Hide() end
        local why = tostring(o.x or "the companion couldn't snooze it")
        say((why:gsub("^%l", string.upper)), true)
        edit:SetFocus()
    end

    -- The presets the companion lists, on the PC's clock (label, then the time for one at a
    -- fixed time), then Custom…; an older companion's are the game's own four. Dismiss first
    -- on a Woke thread, then the presets while snoozing is allowed.
    local snoozeMenu = { isSelected = function() return false end }
    function snoozeMenu.entries()
        local list = {}
        if snoozeMenu.woke then
            list[1] = { text = "Dismiss Woke notification", value = DISMISS }
            if blockedReason("snooze") then return list end
            list[2] = { separator = true }
        end
        if inbox and type(inbox.snz) == "table" then
            for _, c in ipairs(inbox.snz) do
                if type(c) == "table" and type(c.k) == "string" and type(c.l) == "string" then
                    local text = c.w and format("%s  |cff%s%s|r", c.l, Skin.Hex("dim"), c.w) or c.l
                    list[#list + 1] = { text = text, value = c.k }
                end
            end
            list[#list + 1] = { text = "Custom…", value = CUSTOM }
        else
            for _, choice in ipairs(SNOOZE_FOR) do list[#list + 1] = { text = choice[1], value = choice[2] } end
        end
        return list
    end
    -- The thread is the one clicked: its row may list another by the time one is picked.
    function snoozeMenu.pick(value)
        local t = snoozeMenu.thread
        if value == DISMISS then
            UI.Woke()[UI.Waits.Key(envIdOf(t.e), t.id)] = nil
            return UI.Refresh(true)
        end
        if value == CUSTOM then return Actions.OpenSnoozeBox(t) end
        command("snooze", t, type(value) == "string" and { k = value } or { mn = value })
    end

    local function action(r, glyph, onClick)
        local b = CreateFrame("Button", nil, r.actions)
        b:SetSize(16, 16)
        b.glyph = Skin.Glyph(b, glyph, 12, "muted", "OVERLAY")
        b.glyph:SetPoint("CENTER")
        b:SetScript("OnClick", onClick)
        b:SetScript("OnEnter", function(self)
            r.hoverBox:Show() -- the row was just left for this button, but the pointer is still on it
            Skin.Tooltip:SetOwner(self, "ANCHOR_TOP")
            Skin.Tooltip:AddLine(self.tip)
            Skin.Tooltip:Show()
        end)
        b:SetScript("OnLeave", function() Skin.Tooltip:Hide() end)
        Skin.Hover(b)
        return b
    end

    function Actions.Build(r)
        r.hovering = false
        r.actions = CreateFrame("Frame", nil, r)
        r.actions:SetHeight(16)
        r.actions:Hide()
        -- However the pointer left (a menu's click-away layer swallows the row's OnLeave).
        r.actions:SetScript("OnUpdate", function()
            if not r:IsMouseOver() then Actions.Hover(r) end
        end)
        r.settleAction = action(r, "check", function()
            local t = r.thread
            if t then command(t.set and "unsettle" or "settle", t) end
        end)
        r.settleAction:SetPoint("RIGHT", r.actions, "RIGHT", 0, 0)
        -- The check and the word, as in T3.
        r.settleAction.glyph:ClearAllPoints()
        r.settleAction.glyph:SetPoint("LEFT", 2, 0)
        r.settleAction.label = r.settleAction:CreateFontString(nil, "OVERLAY")
        r.settleAction.label:SetFontObject(Skin.fonts.muted)
        r.settleAction.label:SetPoint("LEFT", r.settleAction.glyph, "RIGHT", 2, 0)
        r.snoozeAction = action(r, "clock", function(self)
            local t = r.thread
            if not t then return end
            if t.sn then return command("unsnooze", t) end
            local woke = UI.RowStatus(t) == UI.WOKE
            if not woke and blockedReason("snooze") then return UI.Notice(blockedReason("snooze")) end
            snoozeMenu.thread, snoozeMenu.woke = t, woke
            UI.OpenMenu(self, snoozeMenu)
        end)
        r.snoozeAction:SetPoint("RIGHT", r.settleAction, "LEFT", -2, 0)
        -- What it says when the game has no icon file yet.
        r.snoozeAction.short = r.snoozeAction:CreateFontString(nil, "OVERLAY")
        r.snoozeAction.short:SetFontObject(Skin.fonts.small)
        r.snoozeAction.short:SetPoint("CENTER")
        r.snoozeAction.short:SetText("Zz")
    end

    local function paint(b, kind, name)
        local blocked = blockedReason(kind)
        b.tip = blocked or name
        b:SetEnabled(not blocked)
        Skin.SetGlyphColor(b.glyph, blocked and "dim" or "muted")
    end

    -- Whether the pointer is on the row, and what its two buttons do for this thread.
    function Actions.Refresh(r)
        local t = r.thread
        r.hovering = (t ~= nil and r:IsMouseOver()) and true or false
        if not r.hovering then return end
        paint(r.settleAction, t.set and "unsettle" or "settle", t.set and "Unsettle thread" or "Settle thread")
        local woke = UI.RowStatus(t) == UI.WOKE
        Skin.SetGlyphFile(r.snoozeAction.glyph, woke and "alarm" or "clock")
        if woke then
            r.snoozeAction.tip = "Woke from snooze"
            r.snoozeAction:SetEnabled(true)
            Skin.SetGlyphColor(r.snoozeAction.glyph, { hexColor(UI.WOKE[2]) })
        else
            paint(r.snoozeAction, t.sn and "unsnooze" or "snooze", t.sn and "Wake thread" or "Snooze thread")
        end
        local drawn = UI.GlyphKnown(r.snoozeAction.glyph)
        r.snoozeAction.glyph:SetShown(drawn)
        r.snoozeAction.short:SetShown(not drawn)
        local snoozable = woke or t.sn or not (t.set or Actions.UNSNOOZABLE[t.s])
        r.snoozeAction:SetShown(snoozable and true or false)
        r.settleAction.label:SetText(t.set and "Unsettle" or "Settle")
        local width = math.ceil(r.settleAction.label:GetStringWidth() or 0) + 19
        r.settleAction:SetWidth(width)
        r.actions:SetWidth(width + (snoozable and 18 or 0))
    end

    function Actions.Hover(r)
        Actions.Refresh(r)
        layoutRow(r, r.isCompact, r.hasPr, r.hasMore)
    end
end

-- A row's pull requests: one shows its number, several just +total, listed on hover. An
-- older companion lists none, so its number and +n only show. Without a page to open, a
-- click on them goes through to the row. Returns whether each is there, for layoutRow.
function PullRequests.FillRow(r, t)
    local number, more = (t.pr or ""):match("^(%S+)%s*(.*)$")
    local prs = t.prs or {}
    if prs[2] then number, more = nil, "+" .. #prs end
    local only = not prs[2] and prs[1] or { n = number or "", s = number and t.ps }
    PullRequests.SetLink(r.prLink, only)
    r.prLink:EnableMouse(only.u ~= nil)
    r.prMore.label:SetText(more or "")
    r.prMore:EnableMouse(prs[2] ~= nil)
    PullRequests.Fit(r.prMore)
    return number ~= nil, more ~= nil and more ~= ""
end

-- What a row's +total stands for, listed on hovering it: the thread's pull requests, each
-- opening when clicked. A tooltip can't be clicked, so this is a frame of its own, open
-- while the pointer is on the +total or on it, with a moment to cross from one to the other.
do
    local LINGER, ENTRY_HEIGHT, PAD = 0.2, 18, 4
    local popup = CreateFrame("Frame", "T3WoWPullRequests", frame)
    popup:SetFrameStrata("FULLSCREEN_DIALOG")
    popup:SetFrameLevel(20)
    popup:SetClampedToScreen(true)
    popup:EnableMouse(true)
    Skin.Box(popup, { shape = "control", fill = "card", ring = "border", ringLayer = "BORDER" })
    popup.entries = {}
    popup:Hide()
    -- Closed with the window, it stays closed when the window comes back.
    popup:SetScript("OnHide", function(self) self:Hide() end)
    popup:SetScript("OnUpdate", function(self, elapsed)
        if self:IsMouseOver() or self.anchor:IsMouseOver() then
            self.away = 0
        else
            self.away = self.away + elapsed
            if self.away >= LINGER then self:Hide() end
        end
    end)

    local function entryAt(index)
        local entry = popup.entries[index]
        if not entry then
            entry = PullRequests.TextButton(popup)
            entry:SetHeight(ENTRY_HEIGHT)
            entry:SetPoint("TOPLEFT", PAD, -PAD - (index - 1) * ENTRY_HEIGHT)
            entry.label:ClearAllPoints()
            entry.label:SetPoint("LEFT", 6, 0)
            entry:SetScript("OnClick", function(self)
                PullRequests.Open(popup.env, popup.threadId, self.pr)
                popup:Hide()
            end)
            Skin.Hover(entry)
            popup.entries[index] = entry
        end
        return entry
    end

    function PullRequests.ShowAll(anchor, thread)
        local prs = thread.prs or {}
        popup.anchor, popup.away = anchor, 0
        popup.env, popup.threadId = envIdOf(thread.e), thread.id
        local count, width = #prs, 0
        for index = 1, count do
            local pr, entry = prs[index], entryAt(index)
            local state = PullRequests.STATE[pr.s]
            entry.pr = pr
            entry.label:SetText(PullRequests.Colored(pr.n, pr.s) .. (state and format("  |cff%s%s|r", Skin.Hex("dim"), state[1]) or ""))
            entry:SetEnabled(pr.u ~= nil)
            entry:Show()
            width = math.max(width, entry.label:GetStringWidth() or 0)
        end
        for index = count + 1, #popup.entries do
            popup.entries[index]:Hide()
            popup.entries[index].label:SetText("")
        end
        for index = 1, count do popup.entries[index]:SetWidth(width + 12) end
        popup:SetSize(width + 12 + 2 * PAD, count * ENTRY_HEIGHT + 2 * PAD)
        popup:ClearAllPoints()
        popup:SetPoint("TOPRIGHT", anchor, "BOTTOMRIGHT", 0, -2)
        popup:Show()
    end

    -- The list is drawn again on every update: what's open follows its thread's row, and
    -- closes with it.
    function PullRequests.FollowList()
        if not popup:IsShown() then return end
        for _, r in ipairs(rows) do
            local t = r.thread
            if r:IsShown() and t and t.id == popup.threadId and envIdOf(t.e) == popup.env and t.prs and t.prs[2] then
                return PullRequests.ShowAll(r.prMore, t)
            end
        end
        popup:Hide()
    end
end

-- A finished thread you haven't opened: T3's Done. T3's tools don't say what you've read,
-- so this is what the game saw finish and hasn't opened since; reading it in T3 doesn't clear it.
UI.DONE = { "Done", "34d399", "done" }
function UI.Unread()
    T3WoWDB = T3WoWDB or {}
    T3WoWDB.unread = T3WoWDB.unread or {}
    return T3WoWDB.unread
end

-- A snoozed thread that came back and you haven't opened since: T3's Woke. T3's tools don't
-- say when a thread woke or what you've read, so this is what the game saw snoozed and then
-- awake: a thread it never saw snoozed can't say Woke, and opening one in T3 doesn't clear it.
-- In T3's info blue since 0.1.17, the color of a snoozed thread's wake time.
UI.WOKE = { "Woke", "60a5fa", "alarm" }
function UI.Woke()
    T3WoWDB = T3WoWDB or {}
    T3WoWDB.woke = T3WoWDB.woke or {}
    return T3WoWDB.woke
end

function UI.RowStatus(t)
    local key = UI.Waits.Key(envIdOf(t.e), t.id)
    if UI.AtRest[t.s] and UI.Woke()[key] then return UI.WOKE end
    if t.s == "completed" and not t.set and UI.Unread()[key] then return UI.DONE end
    return STATUS[t.s] or { t.s or "?", "a0a0a0" }
end

-- A run's status says how long it has been going, once that's a minute or more.
function UI.PaintRowStatus(r, t)
    local s = UI.RowStatus(t)
    local elapsed = WORKING[t.s] and t.st and age(t.st) or ""
    r.status:Set((elapsed ~= "" and elapsed ~= "now") and (s[1] .. " " .. elapsed) or s[1], s[2], s[3])
    r.dot:SetColors({ hexColor(s[2]) })
end

-- Which threads just finished, from what each update says against the one before. An
-- update with no threads says nothing: the lists haven't arrived.
function UI.TrackUnread(data)
    local threads = data.threads or {}
    if #threads == 0 then return end
    T3WoWDB = T3WoWDB or {}
    local before, unread, now = T3WoWDB.lastStatus or {}, UI.Unread(), {}
    for _, t in ipairs(threads) do
        local id = data.envs and data.envs[t.e] and data.envs[t.e].id
        if id then
            local key = UI.Waits.Key(id, t.id)
            now[key] = t.s
            if t.s ~= "completed" then
                unread[key] = nil
            elseif before[key] and before[key] ~= "completed" and not UI.Waits.Reading(id, t.id) then
                unread[key] = true
            end
        end
    end
    for key in pairs(unread) do
        if not now[key] then unread[key] = nil end
    end
    T3WoWDB.lastStatus = now
end

-- Which threads just woke. The companion reads each machine's lists in turn, so for a moment
-- a thread can be in two of them (still snoozed wins) or in none: T3WoWDB.snoozed holds it
-- until a list says it's awake, and across a logout, as it may wake meanwhile.
function UI.TrackWoke(data)
    local threads = data.threads or {}
    if #threads == 0 then return end
    T3WoWDB = T3WoWDB or {}
    T3WoWDB.snoozed = T3WoWDB.snoozed or {}
    local snoozed, woke, listed, asleep = T3WoWDB.snoozed, UI.Woke(), {}, {}
    local function envIdFor(t) return data.envs and data.envs[t.e] and data.envs[t.e].id end
    for _, t in ipairs(threads) do
        local id = envIdFor(t)
        if id then
            local key = UI.Waits.Key(id, t.id)
            listed[key] = true
            asleep[key] = asleep[key] or t.sn
        end
    end
    for _, t in ipairs(threads) do
        local id = envIdFor(t)
        local key = id and UI.Waits.Key(id, t.id)
        if key and asleep[key] then
            snoozed[key], woke[key] = true, nil
        elseif key then
            if snoozed[key] and not UI.Waits.Reading(id, t.id) then woke[key] = true end
            snoozed[key] = nil
            if t.set then woke[key] = nil end
        end
    end
    for key in pairs(woke) do
        if not listed[key] then woke[key] = nil end
    end
end

-- Show more, at the end of a group with more threads than the companion listed: the next
-- updates list more of it, for this UI session. Working and Needs you come from the open
-- list, so Open's covers them.
local moreButtons = {}
local function moreButton(key)
    local b = moreButtons[key]
    if not b then
        b = button(key == "open" and listChild or List.dockChild, "Show more", SIZE.row - 8, function(self) ns.Link.Send({ t = "list", g = self.group }) end, "ghost")
        b.group = key
        moreButtons[key] = b
    end
    return b
end

local function renderList()
    for _, r in ipairs(rows) do r:Hide() end
    for _, h in ipairs(List.headers) do h:Hide() end
    for _, b in pairs(moreButtons) do b:Hide() end
    local groups = { pinned = {}, working = {}, open = {}, snoozed = {}, settled = {} }
    local threads = inbox and inbox.threads or {}
    -- A pin brings the whole active group with it, even when search hides the pinned row.
    -- T3 joins by group id across machines. Launcher ids belong to just one machine.
    local pinned, byId, launched = {}, {}, {}
    -- A group's icon lives on its members (T3 0.1.17): the first that has one shows in every
    -- section, as in T3's sidebar.
    local groupIcons = {}
    for _, t in ipairs(threads) do
        byId[t.e .. ":" .. t.id] = t
        if t.g and t.gi and not groupIcons[t.g] then groupIcons[t.g] = t end
        if t.g and t.pin and not t.set and not t.sn then pinned[t.g] = true end
    end
    local function groupOf(t)
        if t.sn then return "snoozed" end
        if t.set then return "settled" end
        if t.pin or pinned[t.g] then return "pinned" end
        if not t.g and inWorking(t.s) then return "working" end
        return "open"
    end
    local words = {}
    for word in (search and search:GetText() or ""):lower():gmatch("%S+") do words[#words + 1] = word end
    local searching = #words > 0
    local function matches(t)
        local e = env(t.e)
        local text = format("%s\n%s\n%s\n%s", t.t or "", t.p or "", e and e.name or "", t.gn or ""):lower()
        for _, word in ipairs(words) do
            if not text:find(word, 1, true) then return false end
        end
        return true
    end
    -- Explicit groups take precedence over launcher nesting. Keep ungrouped launches
    -- under their launcher in the same section, and hide idle orphan tasks until searched.
    for _, t in ipairs(threads) do
        local parent = t.par and byId[t.e .. ":" .. t.par]
        if not matches(t) then
            -- left out by the search
        elseif not t.g and not t.pin and parent and matches(parent) and groupOf(parent) == groupOf(t) then
            local key = t.e .. ":" .. t.par
            launched[key] = launched[key] or {}
            table.insert(launched[key], t)
        elseif searching or t.g or t.pin or not (t.par or t.ag) or t.mv or parent or t.set or inWorking(t.s) or UI.Waits.NeedsYou(t.s) then
            table.insert(groups[groupOf(t)], t)
        end
    end
    local compact = compactList()
    local rowHeight = compact and Skin.Theme().compactHeight or Skin.Theme().rowHeight
    local y, rowIndex, headerIndex = 0, 0, 0
    local folded = searching and search.folded or collapsed
    local more = inbox and type(inbox.more) == "table" and inbox.more or {}
    -- group: the thread that carries a named group's icon (`gi`) and color (`gc`).
    local function heading(parent, key, label, count, indent, group)
        headerIndex = headerIndex + 1
        local h = header(headerIndex, parent)
        h:SetWidth(SIZE.row - indent)
        local icon = group and tonumber(group.gi)
        local color = group and type(group.gc) == "string" and group.gc:match("^%x%x%x%x%x%x$")
        h.icon:SetTexture(icon)
        h.icon:SetShown(icon ~= nil)
        h.text:SetPoint("LEFT", icon and 38 or 20, 0)
        h.text:SetText(color and format("|cff%s%s|r", color, label) or label)
        h.count:SetText(count)
        Skin.PointGlyph(h.chevron, folded[key])
        h:SetPoint("TOPLEFT", indent, -y)
        h:SetScript("OnClick", function()
            folded[key] = not folded[key]
            renderList()
        end)
        h:Show()
        y = y + 28
        return not folded[key]
    end
    local function section(key, label, parent)
        local count = #groups[key]
        if count == 0 and not more[key] and (searching or key == "pinned") then return end
        -- Only recent settled threads are listed. The count is all of them, as in T3.
        if key == "settled" and not searching and inbox and inbox.settledTotal then count = math.max(count, inbox.settledTotal) end
        if heading(parent, key, label, count, 0) then
            local placed = {}
            local function place(t, indent)
                local id = t.e .. ":" .. t.id
                if placed[id] then return end
                placed[id] = true
                rowIndex = rowIndex + 1
                local r = row(rowIndex, parent)
                r.thread = t
                if selected and not selected.new and selected.id == t.id and selected.env == envIdOf(t.e) then
                    local key = UI.Waits.Key(selected.env, t.id)
                    UI.Unread()[key], UI.Woke()[key] = nil, nil
                end
                UI.RowActions.Refresh(r)
                layoutRow(r, compact, PullRequests.FillRow(r, t))
                r.title:SetText(t.t ~= "" and t.t or "Untitled")
                local e = env(t.e)
                r.project:SetText(t.p or "")
                r.sub:SetText(e and e.name or "?")
                UI.PaintRowStatus(r, t)
                -- `la`: when T3's sidebar ages the row from (an older companion sends only `at`).
                r.age:SetText(age(t.la or t.at))
                local isSelected = selected and not selected.new and selected.id == t.id and selected.env == envIdOf(t.e)
                r.box:SetColors(isSelected and "selected" or false, isSelected and "selectedRing" or false)
                r:SetPoint("TOPLEFT", indent, -y)
                -- A thread with no project has no line for it.
                local height = (compact or (t.p or "") ~= "") and rowHeight or rowHeight - 15
                r:SetSize(SIZE.row - indent, height)
                r:Show()
                y = y + height + (compact and 1 or 2)
                for _, child in ipairs(launched[id] or {}) do place(child, math.min(indent + 14, 42)) end
            end
            -- Open and Snoozed list named groups first. Pinned and Settled keep each
            -- group at its first member's position in the list.
            local members = {}
            for _, t in ipairs(groups[key]) do
                if t.g then
                    members[t.g] = members[t.g] or {}
                    table.insert(members[t.g], t)
                end
            end
            local groupsFirst = key == "open" or key == "snoozed"
            for _, t in ipairs(groups[key]) do
                local block = members[t.g]
                if block and t == block[1] then
                    if heading(parent, key .. ":" .. t.g, t.gn, #block, 12, groupIcons[t.g]) then
                        for _, member in ipairs(block) do place(member, 12) end
                    end
                elseif not t.g and not groupsFirst then
                    place(t, 0)
                end
            end
            if groupsFirst then
                for _, t in ipairs(groups[key]) do if not t.g then place(t, 0) end end
            end
            if more[key] then
                local b = moreButton(key)
                b:SetPoint("TOPLEFT", 4, -y - 2)
                b:Show()
                y = y + 32
            end
        end
    end
    section("pinned", "Pinned", listChild)
    section("open", "Open", listChild)
    List.openHeight, y = y, 0
    section("working", "Working", List.dockChild)
    section("snoozed", "Snoozed", List.dockChild)
    section("settled", "Settled", List.dockChild)
    search.none:SetShown(headerIndex == 0)
    List.dockHeight = y
    listChild:SetHeight(math.max(List.openHeight, 1))
    List.dockChild:SetHeight(math.max(y, 1))
    List.FitDock()
    PullRequests.FollowList()
end

-- While the window is open: running threads' elapsed time.
do
    local ticker, since = CreateFrame("Frame", nil, frame), 0
    ticker:SetScript("OnUpdate", function(_, elapsed)
        since = since + elapsed
        if since < 15 then return end
        since = 0
        for _, r in ipairs(rows) do
            if r:IsShown() and r.thread and WORKING[r.thread.s] then UI.PaintRowStatus(r, r.thread) end
        end
    end)
end

-- Search, over the list as in T3's sidebar: typing narrows the list (renderList), Enter
-- opens the first thread it shows, Escape clears it. It searches the threads the companion
-- listed; Show more lists more of a group.
search = CreateFrame("EditBox", "T3WoWSearch", frame)
search:SetPoint("TOPLEFT", 10, -SIZE.title - 8)
search:SetSize(LIST_WIDTH - 50, 26) -- New Thread is beside it
search:SetAutoFocus(false)
search:SetMaxLetters(80)
search:SetFontObject(Skin.fonts.text)
search:SetTextInsets(28, 24, 0, 0)
search.folded = {} -- groups folded during this search
search.box = Skin.Box(search, { shape = "control", fill = "input", ring = "border" })
search.glyph = Skin.Glyph(search, "search", 14, "muted", "OVERLAY")
search.glyph:SetPoint("LEFT", 9, 0)
-- A game started before this version found no search.tga: no glyph, rather than a square.
-- Asked each time the window shows, as the answer can come a while after SetTexture.
search:SetScript("OnShow", function(self)
    local known = not self.glyph.GetTextureFilePath or self.glyph:GetTextureFilePath()
    self.glyph:SetShown(known ~= nil and known ~= "")
end)
search.placeholder = search:CreateFontString(nil, "OVERLAY")
search.placeholder:SetFontObject(Skin.fonts.muted)
search.placeholder:SetPoint("LEFT", 28, 0)
search.placeholder:SetText("Search")
-- A small x to clear what is typed, there only while something is.
search.clear = Skin.CloseButton(search, function()
    search:SetText("")
    search:ClearFocus()
end)
search.clear:SetSize(18, 18)
search.clear.glyph:SetSize(12, 12)
search.clear:SetPoint("RIGHT", -4, 0)
search.clear:Hide()
search.none = listChild:CreateFontString(nil, "OVERLAY")
search.none:SetFontObject(Skin.fonts.muted)
search.none:SetPoint("TOPLEFT", 10, -8)
search.none:SetText("No threads match")
search.none:Hide()
search:SetScript("OnEditFocusGained", function(self) self.box:SetColors(nil, "focus") end)
search:SetScript("OnEditFocusLost", function(self) self.box:SetColors(nil, "border") end)
search:SetScript("OnTextChanged", function(self)
    local text = self:GetText()
    self.placeholder:SetShown(text == "")
    self.clear:SetShown(text ~= "")
    if not text:find("%S") then self.folded = {} end
    listScroll:SetVerticalScroll(0)
    List.dock:SetVerticalScroll(0)
    renderList()
end)
search:SetScript("OnEscapePressed", function(self)
    self:SetText("")
    self:ClearFocus()
end)
search:SetScript("OnEnterPressed", function(self)
    self:ClearFocus()
    local first = rows[1]
    if self:GetText():find("%S") and first and first:IsShown() then UI.Select(first.thread) end
end)

-- ---------------------------------------------------------------- conversation

local right = CreateFrame("Frame", nil, frame)
right:SetPoint("TOPLEFT", LIST_WIDTH + 1, -SIZE.title - 1)
right:SetPoint("BOTTOMRIGHT", -1, SIZE.footer + 1)

-- The thread's title, then its machine, age and branch; a line under them. Its status is in the list.
local viewTitle = right:CreateFontString(nil, "OVERLAY")
viewTitle:SetFontObject(Skin.fonts.title)
viewTitle:SetPoint("TOPLEFT", 18, -12)
viewTitle:SetPoint("RIGHT", -18, 0)
viewTitle:SetJustifyH("LEFT")
viewTitle:SetWordWrap(false)
local viewMeta = right:CreateFontString(nil, "OVERLAY")
viewMeta:SetFontObject(Skin.fonts.small)
viewMeta:SetJustifyH("LEFT")
-- One line: a long branch is cut short with "…" at the panel's edge.
viewMeta:SetWordWrap(false)
do
    local headerLine = Skin.Line(right)
    headerLine:SetPoint("TOPLEFT", 0, -SIZE.header)
    headerLine:SetPoint("TOPRIGHT", 0, -SIZE.header)
end

-- The open thread's pull requests, at the right of the line under the title.
do
    local links = {}
    local function linkAt(index)
        local link = links[index]
        if not link then
            link = PullRequests.NewLink(right, function() return selected.env, selected.id end)
            links[index] = link
        end
        return link
    end

    -- Laid out from the right edge, level with the line under the title, so what's before them is
    -- what gets cut short. Returns the leftmost, or nil when there are none. Off the title,
    -- not the text beside them: that text is anchored to these, and the game refuses a loop.
    function PullRequests.Place(prs)
        local leftmost
        for i = #prs, 1, -1 do
            local link = linkAt(i)
            PullRequests.SetLink(link, prs[i])
            link:ClearAllPoints()
            if leftmost then
                link:SetPoint("RIGHT", leftmost, "LEFT", -6, 0)
            else
                link:SetPoint("TOPRIGHT", viewTitle, "BOTTOMRIGHT", PullRequests.titleInset, -6)
            end
            link:Show()
            leftmost = link
        end
        for i = #prs + 1, #links do
            links[i]:Hide()
            links[i].label:SetText("")
        end
        return leftmost
    end
end

-- What the header says under the title; prs is the thread's pull requests, if it has any.
local function setViewMeta(text, prs)
    viewMeta:ClearAllPoints()
    viewMeta:SetPoint("TOPLEFT", viewTitle, "BOTTOMLEFT", 0, -8)
    local leftmost = PullRequests.Place(prs or {})
    if leftmost then
        viewMeta:SetPoint("RIGHT", leftmost, "LEFT", -10, 0)
    else
        viewMeta:SetPoint("RIGHT", right, "RIGHT", -18, 0)
    end
    viewMeta:SetText(text or "")
end

-- The conversation takes whatever width the list leaves; it follows the window's size.
local function messageWidth() return frame:GetWidth() - LIST_WIDTH - 46 end
local messageScroll, messageChild = makeScroll(right, messageWidth())
messageScroll:SetPoint("TOPLEFT", 18, -SIZE.header - 12)
messageScroll:SetPoint("BOTTOMRIGHT", -26, SIZE.composer)
-- By index: a message's, then (sending) at count + 1 and Working… at count + 2. That can
-- leave a gap (Working… with no echo before it), so go through them with pairs: ipairs
-- stopped at the gap and left the last Working… shown under the next reply.
local messageStrings = {}
local earlier = button(messageChild, "Show earlier messages", 180, function() ns.Link.Send({ t = "more" }) end, "ghost")
local openCopy -- the copy box, made after the composer
-- Pictures: pages an agent showed and images a message embeds, drawn by the companion
-- into image slot files (img\NNNN.tga). A message item with `im` = { f = slot, w, h }.
local Pictures = { used = 0, pool = {} }

-- ---------------------------------------------------------------- copy icons
-- While the pointer is on a message, a copy icon shows at its top right, as in T3, and one
-- on each of its code blocks (a turn's changed files have one too). A click asks the
-- companion to put the message on the clipboard as T3 has its markdown, or the block's code
-- without its fences: the game names it by its place in the thread (item.p, and b, the
-- block's number), never sends its text, and the icon says "Copying…", then "Copied" or
-- "Couldn't copy" (the reason goes on the notice line). A companion older than that (no
-- inbox.cp), or a game whose commands aren't signed, opens the copy box instead.
-- Shift-click or right-click a message to select part of it in the copy box.
-- Fields hold false rather than nil: the test game answers any missing field.
UI.Copy = { pool = {}, used = 0, hovered = false, state = false }
do
    local Copy = UI.Copy
    local DONE_FOR, FAILED_FOR, WAIT = 2, 4, 20
    local LABEL = { copying = "Copying…", copied = "Copied", failed = "Couldn't copy" }
    local GLYPH = { copying = "spinner", copied = "check", failed = "close" }
    local COLOR = { copied = "accent", failed = "warn" }
    local SELECT = "Shift-click or right-click the message to select part of it."
    local SELECT_LIST = "Shift-click or right-click the card to select part of the list."

    -- What a button copies: { env, id, p, b, key, boxText }, p false when the companion
    -- didn't say where the message is (an older one).
    local function key(env, id, p, b)
        return format("%s|%s|%s|%s", tostring(env), tostring(id), tostring(p), tostring(b or 0))
    end

    -- Whether the companion copies it, or the copy box opens instead.
    function Copy.ByCompanion(target)
        return target.p ~= false and inbox ~= nil and inbox.cp == true and not inbox.uns
    end

    local function make()
        local b = UI.IconButton(messageChild, "copy", "Copy", "Copy", function(self) Copy.Click(self) end)
        b:SetSize(22, 22)
        b.glyph:SetSize(14, 14)
        -- Over the message's button and the links in it, on a backing of its own over the text.
        b:SetFrameLevel(messageChild:GetFrameLevel() + 4)
        Skin.Box(b, { shape = "control", fill = "raised", ring = "border" })
        b.status = b:CreateFontString(nil, "OVERLAY")
        b.status:SetFontObject(Skin.fonts.small)
        b.status:SetPoint("RIGHT", b, "LEFT", -8, 0)
        b.statusBox = Skin.Box(b, { shape = "control", fill = "raised", ring = "border", free = true })
        b.statusBox:SetPoint("TOPLEFT", b.status, "TOPLEFT", -6, 5)
        b.statusBox:SetPoint("BOTTOMRIGHT", b.status, "BOTTOMRIGHT", 6, -5)
        b.own, b.dy = false, false
        b:HookScript("OnEnter", function(self)
            if self.more then
                Skin.Tooltip:AddLine(self.more)
                Skin.Tooltip:Show()
            end
            Copy.Hover(self.owner)
        end)
        return b
    end

    -- Hides every icon, before a render hands them out again.
    function Copy.Release()
        for _, b in ipairs(Copy.pool) do
            b:Hide()
            b.owner = false
        end
        Copy.used = 0
    end

    -- A message's own icon sits at its top right, or, with its top scrolled out of view, at
    -- the top of the view (never below the message's end), so it and what it says show.
    local function pin(b)
        local hit = b.owner.hit
        local dy = -2
        local top, hitTop, hitBottom = messageScroll:GetTop(), hit:GetTop(), hit:GetBottom()
        if top and hitTop and hitTop > top then
            dy = top - hitTop - 2
            if hitBottom then dy = math.max(dy, hitBottom - hitTop + 24) end
        end
        if dy ~= b.dy then
            b.dy = dy
            b:ClearAllPoints()
            b:SetPoint("TOPRIGHT", hit, "TOPRIGHT", -2, dy)
            return true
        end
    end

    -- Whether code icon b sits where its message's own icon, pinned down the view, is: the
    -- pinned one takes the place, so a click there can't mean either.
    local function covered(b)
        local own = rawget(b.owner, "copyIcon")
        if b.own or not own or not own.dy or own.dy == -2 then return false end
        local top, bottom, ownTop, ownBottom = b:GetTop(), b:GetBottom(), own:GetTop(), own:GetBottom()
        return top ~= nil and bottom ~= nil and ownTop ~= nil and ownBottom ~= nil and top > ownBottom and bottom < ownTop
    end

    -- The message one of whose icons says how its copy went: its other icons stay hidden
    -- meanwhile, so none covers what that one says.
    local function busyOwner()
        local st = Copy.state
        for i = 1, Copy.used do
            local b = Copy.pool[i]
            if st and b.p ~= false and st.key == b.key then return b.owner end
        end
        return false
    end

    -- Shows a button as what it copies stands: being copied, copied, refused, or the icon.
    function Copy.Paint(b, busy)
        if busy == nil then busy = busyOwner() end
        local st = Copy.state
        local phase = st and b.p ~= false and st.key == b.key and st.phase or nil
        Skin.SetGlyphFile(b.glyph, GLYPH[phase] or "copy")
        Skin.SetGlyphColor(b.glyph, COLOR[phase] or "muted")
        local drawn = UI.GlyphKnown(b.glyph)
        b.glyph:SetShown(drawn)
        b.short:SetShown(not drawn)
        b:SetWidth(drawn and 22 or 40)
        b.status:SetText(LABEL[phase] or "")
        b.status:SetShown(phase ~= nil)
        b.statusBox:SetShown(phase ~= nil)
        local shown = phase ~= nil or (b.owner ~= false and b.owner == Copy.hovered and b.owner ~= busy)
        if shown and b.own then pin(b) end
        b:SetShown(shown and (phase ~= nil or not covered(b)))
    end

    function Copy.PaintAll()
        local busy = busyOwner()
        for i = 1, Copy.used do Copy.Paint(Copy.pool[i], busy) end
    end

    -- An icon on message fs copying `what` = { p, b, text (for the copy box), tip, more },
    -- placed by the SetPoint arguments that follow (none: the message's own, pinned).
    function Copy.Add(fs, what, ...)
        Copy.used = Copy.used + 1
        local b = Copy.pool[Copy.used]
        if not b then
            b = make()
            Copy.pool[Copy.used] = b
        end
        b.owner, b.p, b.b, b.k, b.boxText = fs, what.p, what.b or false, what.k or false, what.text
        b.env, b.id = selected and selected.env or false, selected and selected.id or false
        b.key = key(b.env, b.id, b.p, b.b)
        b.tip, b.more = what.tip, what.more or false
        b.own, b.dy = select("#", ...) == 0, false
        b:ClearAllPoints()
        if b.own then b:SetPoint("TOPRIGHT", fs.hit, "TOPRIGHT", -2, -2) else b:SetPoint(...) end
        Copy.Paint(b)
        return b
    end

    -- The icons of a message (or a turn's changed files): its own, and one for each code block
    -- drawn (codes, from Mono.Place), each at its top right.
    function Copy.ForItem(fs, item, codes)
        local p = type(item.p) == "number" and item.p or false
        local list = type(item.cf) == "table"
        local own = Copy.Add(fs, { p = p, text = item.cx or item.x, tip = list and "Copy the list" or "Copy", more = list and SELECT_LIST or SELECT })
        fs.copyIcon = own
        for _, code in ipairs(codes or {}) do
            local what = { p = p, b = code.b, k = code.k, text = code.text, tip = "Copy code", more = "Copies the code alone, without the rest of the message." }
            Copy.Add(fs, what, unpack(code.at))
        end
    end

    -- The pointer is on message fs (false: on none): its icons show.
    function Copy.Hover(fs)
        if Copy.hovered == fs then return end
        local was = Copy.hovered
        Copy.hovered = fs or false
        if was and was ~= fs then was.hover:Hide() end
        Copy.PaintAll()
    end
    messageScroll:HookScript("OnHide", function() Copy.Reset() end)

    -- Whether the pointer is still on message fs, or on one of its icons (which can stick
    -- out of a narrow message), inside the conversation.
    -- (Or between them: an icon of a narrow message can sit a little apart from it, and the
    -- box around the message and its shown icons counts as on it.)
    function Copy.Over(fs)
        if not messageScroll:IsMouseOver() then return false end
        if fs.hit:IsShown() and fs.hit:IsMouseOver() then return true end
        local left, right, bottom, top = fs.hit:GetLeft(), fs.hit:GetRight(), fs.hit:GetBottom(), fs.hit:GetTop()
        for i = 1, Copy.used do
            local b = Copy.pool[i]
            if b.owner == fs and b:IsShown() then
                if b:IsMouseOver() then return true end
                local l, r, bo, t = b:GetLeft(), b:GetRight(), b:GetBottom(), b:GetTop()
                if left and l and r and bo and t then
                    left, right, bottom, top = math.min(left, l), math.max(right, r), math.min(bottom, bo), math.max(top, t)
                end
            end
        end
        local x, y = GetCursorPosition()
        local scale = fs.hit:GetEffectiveScale()
        if not (left and x and y and scale and scale > 0) then return false end
        x, y = x / scale, y / scale
        return x >= left and x <= right and y >= bottom and y <= top
    end

    -- Copies `target` (a button, or what one held when a menu opened).
    function Copy.Click(target)
        if not Copy.ByCompanion(target) then return openCopy(target.boxText) end
        -- When it was clicked: a copy that waits too long is refused, not run later.
        -- A block goes with the companion's mark of its first line (k), so the block copied
        -- is the one drawn.
        local s = ns.Link.Send({ t = "copy", e = target.env, id = target.id, p = target.p, b = target.b or nil, k = target.b and target.k or nil, at = time() })
        if not s then return end
        -- An earlier copy's failure on the notice line is old news now.
        if type(notice) == "string" and notice:find("Couldn't copy", 1, true) then
            notice, UI.noticeKept = nil, nil
            UI.Refresh()
        end
        awaiting[s] = { kind = "copy", at = GetTime() }
        Copy.state = { key = target.key, s = s, phase = "copying", at = GetTime() }
        Copy.PaintAll()
    end

    -- What the companion said of copy command s; true when it's the copy being shown.
    function Copy.Outcome(s, ok)
        local st = Copy.state
        if not st or st.s ~= s then return false end
        st.phase, st.untilT = ok and "copied" or "failed", GetTime() + (ok and DONE_FOR or FAILED_FOR)
        Copy.PaintAll()
        return true
    end

    -- Right-click on a message: copy it, or select part of it in the copy box. What the
    -- message holds is taken now: the conversation can be drawn again, its strings and
    -- icons handed to other messages, before an entry is picked.
    local anchor = CreateFrame("Frame", nil, UIParent)
    anchor:SetSize(1, 1)
    function Copy.Menu(fs)
        local icon = rawget(fs, "copyIcon")
        local target = icon and { env = icon.env, id = icon.id, p = icon.p, b = icon.b, key = icon.key, boxText = icon.boxText }
        local text = fs.hit.copyText
        local env, id = selected and selected.env, selected and selected.id
        local x, y = GetCursorPosition()
        local scale = UIParent:GetEffectiveScale()
        if not scale or scale <= 0 then scale = 1 end
        anchor:ClearAllPoints()
        anchor:SetPoint("TOPLEFT", UIParent, "BOTTOMLEFT", (x or 0) / scale, (y or 0) / scale)
        UI.OpenMenu(anchor, {
            entries = function()
                local list = {}
                if target then list[1] = { text = "Copy", value = "copy" } end
                list[#list + 1] = { text = "Select text…", value = "select" }
                return list
            end,
            isSelected = function() return false end,
            pick = function(value)
                -- The conversation moved on (another thread, another sign-in): nothing to do.
                if not selected or selected.env ~= env or selected.id ~= id then return end
                if value == "copy" and target then
                    Copy.Click(target)
                elseif value == "select" and text then
                    openCopy(text)
                end
            end,
        })
    end

    -- Leaving the conversation (another thread, another sign-in, the window hidden): no
    -- message is hovered, and a menu opened on one closes.
    function Copy.Reset()
        Copy.Hover(false)
        UI.CloseMenu(anchor)
    end

    -- The pointer on a message (its quote or a pull request it names take the pointer from
    -- its button, so it's found by where the pointer is) shows its icons, and leaving it
    -- hides them; its own icon follows the view; a copy's outcome shows for a moment.
    local driver = CreateFrame("Frame", nil, messageScroll)
    local nextLook = 0
    driver:SetScript("OnUpdate", function()
        local fs = Copy.hovered
        if fs and not Copy.Over(fs) then Copy.Hover(false) end
        if not Copy.hovered and GetTime() >= nextLook and messageScroll:IsMouseOver() then
            nextLook = GetTime() + 0.1
            for _, other in pairs(messageStrings) do
                if other.hit:IsShown() and other.hit:IsMouseOver() then
                    if not other.bubble.shown then other.hover:Show() end
                    Copy.Hover(other)
                    break
                end
            end
        end
        local moved = false
        for i = 1, Copy.used do
            local b = Copy.pool[i]
            if b.own and b:IsShown() and pin(b) then moved = true end
        end
        if moved then Copy.PaintAll() end
        local st = Copy.state
        if not st then return end
        local now = GetTime()
        if st.phase == "copying" and now - st.at > WAIT then
            -- Given up: a late answer says nothing more (the companion refuses it by then).
            awaiting[st.s] = nil
            Copy.Outcome(st.s, false)
            notice, UI.noticeKept = "|cffff4040Couldn't copy: the companion didn't answer in time.|r", now + 30
            UI.Refresh()
        elseif st.untilT and now >= st.untilT then
            Copy.state = false
            Copy.PaintAll()
        end
    end)
end

-- Each message has a button over it, for the pointer: it shows the message's copy icons,
-- and Shift-click or right-click selects part of it in the copy box. A picture's enlarges
-- it, and a row of the agent's work opens. Your messages sit in a bubble on the right; the
-- agent's run the full width.
local function messageString(index)
    local fs = messageStrings[index]
    if not fs then
        fs = messageChild:CreateFontString(nil, "OVERLAY")
        fs:SetFontObject(Skin.fonts.text)
        fs:SetWidth(messageWidth() - 8)
        fs:SetJustifyH("LEFT")
        fs:SetWordWrap(true)
        fs:SetSpacing(2)
        -- The bubble, the button and the hover tint are placed around the message as it is
        -- drawn (anchorMessage): its text alone, or the pieces of a message with code.
        fs.bubble = Skin.Box(messageChild, { shape = "panel", fill = "raised", ring = "border", free = true })
        fs.bubble:Hide()
        local hit = CreateFrame("Button", nil, messageChild)
        -- The hover tint sits behind the text, on the conversation itself.
        fs.hover = Skin.Box(messageChild, { shape = "control", fill = "hover", free = true, sub = -7 })
        fs.hover:Hide()
        hit:RegisterForClicks("LeftButtonUp", "RightButtonUp")
        hit:SetScript("OnClick", function(self, mouse)
            if mouse ~= "RightButton" then
                if self.work then return UI.Work.Toggle(self.work) end
                if self.play then return Pictures.Play(self.play) end
                if self.picture then return Pictures.Zoom(self.picture) end
            end
            -- A plain click on a message does nothing: its icon copies.
            if not self.copyText then return end
            if mouse == "RightButton" then return UI.Copy.Menu(fs) end
            if IsShiftKeyDown() then openCopy(self.copyText) end
        end)
        hit:SetScript("OnEnter", function(self)
            if not self.work and not self.picture and not self.play then return end
            Skin.Tooltip:SetOwner(self, "ANCHOR_RIGHT")
            if self.work then
                Skin.Tooltip:AddLine(UI.Work.open[self.work.l] and "Click to collapse" or "Click to expand")
            elseif self.play then
                Skin.Tooltip:AddLine(self.play.v and "Click to play it on your computer" or "Click to play it on your computer; click again to stop (a file it opens in another player stops there)")
            else
                Skin.Tooltip:AddLine("Click to enlarge")
            end
            Skin.Tooltip:Show()
        end)
        hit:SetScript("OnLeave", function() Skin.Tooltip:Hide() end)
        hit:HookScript("OnEnter", function()
            if not fs.bubble.shown then fs.hover:Show() end
            UI.Copy.Hover(fs)
        end)
        -- Onto its copy icon, the pointer is still on the message.
        hit:HookScript("OnLeave", function() if not UI.Copy.Over(fs) then fs.hover:Hide() end end)
        hit:HookScript("OnHide", function() fs.hover:Hide() end)
        hit:Hide()
        hit.picture = false
        hit.play = false
        hit.work = false
        hit.copyText = false
        fs.copyIcon = false
        fs.hit = hit
        messageStrings[index] = fs
    end
    return fs
end

-- The conversation is laid out top to bottom, each piece hung from the bottom of the one
-- before it, so the game places it by the height its text really has. A height read just
-- after SetText can still be the string's old text's (text is laid out later), which once
-- drew "Working…" over a long reply that had taken the string "Working…" used before.
local flow = {}
local function flowStart(top) flow.last, flow.x, flow.gap = nil, 0, top end
-- Places a region x from the left, below the last one; `after` is the space under it.
local function place(region, x, after)
    region:ClearAllPoints()
    region:SetPoint("TOPLEFT", flow.last or messageChild, flow.last and "BOTTOMLEFT" or "TOPLEFT", x - flow.x, -flow.gap)
    region:Show()
    flow.last, flow.x, flow.gap = region, x, after
end

-- ---------------------------------------------------------------- quotes
-- Your quotes of the agent's responses (T3's Cite in composer) come as segments of your
-- message: { q = the quote, cm = your comment, id, and where its source is: i = the item
-- it quotes (from 1), ea = earlier in this thread (not loaded), or e and th = a thread of
-- its own; none of these when it's gone }. The item quoted carries hl = { { id, piece,
-- first byte, last byte }, ... }: where the quoted words are in what it's drawn from (its
-- segment, or 0 for its text). Clicking a quote goes to its source and marks those words in
-- the cited color for a moment, as T3 does.
-- A file selection comes as { q = filename and lines, file = true }. T3 has the excerpt.
UI.Quote = { HOLD = 2.7 }
do
    local Quote = UI.Quote

    -- The ranges marked for quote `id` in an item: { [piece] = { { first, last }, ... } }.
    function Quote.Ranges(item, id)
        local by
        for _, h in ipairs(type(item.hl) == "table" and item.hl or {}) do
            if type(h) == "table" and h[1] == id and type(h[3]) == "number" and type(h[4]) == "number" then
                by = by or {}
                local list = by[h[2]] or {}
                by[h[2]] = list
                list[#list + 1] = { h[3], h[4] }
            end
        end
        for _, list in pairs(by or {}) do table.sort(list, function(a, b) return a[1] < b[1] end) end
        return by
    end

    -- Game markup `s` with bytes first..last of each range in `color` (hex). Color codes
    -- inside give way to it, and the color in effect at a range's end comes back after it.
    -- Lines and inline code marks close the color and open it again, since a message with
    -- code is drawn run by run.
    function Quote.Mark(s, ranges, color)
        local open, out, active, inside, r = "|cff" .. color, {}, nil, false, 1
        local i, n = 1, #s
        while i <= n do
            -- A range that starts before here (overlapping the last) is passed over.
            while not inside and ranges[r] and ranges[r][1] < i do r = r + 1 end
            local range = ranges[r]
            if not inside and range and i == range[1] then
                -- A color that would hold nothing is dropped instead of closed.
                if active and out[#out] == active then out[#out] = nil elseif active then out[#out + 1] = "|r" end
                out[#out + 1] = open
                inside = true
            end
            local two, token = s:sub(i, i + 1), nil
            if two == "||" or two == "|r" then
                token = two
            elseif two == "|c" and s:sub(i + 2, i + 9):match("^%x%x%x%x%x%x%x%x$") then
                token = s:sub(i, i + 9)
            else
                token = s:sub(i, i)
            end
            if token == "|r" or #token == 10 then
                active = token ~= "|r" and token or nil
                if not inside then out[#out + 1] = token end
            elseif inside and (token == "\1" or token == "\2" or token == "\n") then
                out[#out + 1] = "|r" .. token .. open
            else
                out[#out + 1] = token
            end
            i = i + #token
            if inside and i > range[2] then
                out[#out + 1] = "|r" .. (active or "")
                inside, r = false, r + 1
            end
        end
        if inside then out[#out + 1] = "|r" end
        return table.concat(out)
    end

    -- Plain text `s` (a code block's) as game text, with the ranges in `color`.
    function Quote.MarkPlain(s, ranges, color)
        local function escape(t) return (t:gsub("|", "||")) end
        local out, pos = {}, 1
        for _, range in ipairs(ranges or {}) do
            -- A range overlapping the last is passed over.
            if range[1] >= pos then
                out[#out + 1] = escape(s:sub(pos, range[1] - 1))
                out[#out + 1] = "|cff" .. color .. escape(s:sub(range[1], range[2])):gsub("\n", "|r\n|cff" .. color) .. "|r"
                pos = range[2] + 1
            end
        end
        out[#out + 1] = escape(s:sub(pos))
        return table.concat(out)
    end

    -- What a quote's tooltip says.
    function Quote.Tip(seg)
        if seg.file then return "Click to open this thread in T3 and see the file or diff lines" end
        if seg.i then return "Click to go to the quoted message" end
        if seg.ea then return "Click to load earlier messages and go to the quoted one" end
        if seg.th then return "Quoted from another thread: click to open it" end
        if seg.far then return "The quoted message is further back than the game can show" end
        return "The quoted message is no longer in this thread"
    end
end

-- ---------------------------------------------------------------- code and tables
-- A message with code or a table also comes cut into segments (the companion's
-- wow_segments): prose (game text, inline code between \1 and \2), code blocks ({ c }) and
-- tables ({ t = rows, the header first; a = column alignments }), code and cells as plain
-- text. Each is a piece of its own in the flow: code and tables in the monospace font on a
-- code box, so each theme styles them. A string has one font, so prose with inline code is
-- laid out run by run. Pieces come from pools and are handed out again on every render.
local Mono = { pools = {}, used = {}, codes = {} }
do
    local WHITE = "Interface\\Buttons\\WHITE8X8"
    local PAD, CHIP = 8, 3 -- inside a code box; around inline code

    local function take(kind, make)
        local list = Mono.pools[kind]
        if not list then
            list = {}
            Mono.pools[kind] = list
        end
        local n = (Mono.used[kind] or 0) + 1
        Mono.used[kind] = n
        local obj = list[n]
        if not obj then
            obj = make()
            list[n] = obj
        end
        obj:ClearAllPoints()
        obj:Show()
        return obj
    end

    -- Hides every piece, before a render hands them out again.
    function Mono.Release()
        for _, list in pairs(Mono.pools) do
            for _, obj in ipairs(list) do
                obj:Hide()
                if obj.box then obj.box:Hide() end
                if obj.chip then obj.chip:Hide() end
            end
        end
        Mono.used = {}
    end

    -- Widths are measured on a string that is never seen, with no width of its own. A
    -- font object brings its text color with it, alpha and all, so the color is cleared
    -- after each one: the game showed the last measured text otherwise.
    local meter = messageChild:CreateFontString(nil, "OVERLAY")
    meter:SetAlpha(0)
    meter:SetWordWrap(false)
    meter:SetPoint("TOPLEFT")
    local function measure(font, text)
        meter:SetFontObject(font)
        meter:SetTextColor(0, 0, 0, 0)
        meter:SetText(text)
        return meter:GetStringWidth() or 0
    end

    local function fontSize(font, fallback)
        local _, size = font:GetFont()
        return type(size) == "number" and size > 0 and size or fallback
    end

    -- One character of the monospace font (an estimate until the font has loaded).
    local function charWidth()
        local w = measure(Skin.fonts.mono, "0000000000") / 10
        return w > 0 and w or fontSize(Skin.fonts.mono, 12) * 0.6
    end

    local function widestLine(font, text)
        local widest = 0
        for line in (text .. "\n"):gmatch("(.-)\n") do widest = math.max(widest, measure(font, line)) end
        return widest
    end

    local function chars(s)
        local out = {}
        for ch in s:gmatch("[^\128-\191][\128-\191]*") do out[#out + 1] = ch end
        return out
    end

    -- A table as lines of plain text, its columns padded to one width, "│" between them and
    -- a rule under the header, in at most `room` characters: when it doesn't fit, the widest
    -- columns are cut down until it does (to 3 characters at least, then the last columns
    -- give way to a "…" column), and a cell cut short ends in "…".
    function UI.TableLines(rows, align, room)
        local n = 0
        for _, row in ipairs(rows) do n = math.max(n, type(row) == "table" and #row or 0) end
        if n == 0 then return {} end
        local cells, widths = {}, {}
        for j = 1, n do widths[j] = 1 end
        for i, row in ipairs(rows) do
            if type(row) ~= "table" then row = {} end
            cells[i] = {}
            for j = 1, n do
                cells[i][j] = chars(tostring(row[j] or ""))
                widths[j] = math.max(widths[j], #cells[i][j])
            end
        end
        local cap = 0
        for j = 1, n do cap = math.max(cap, widths[j]) end
        local function total()
            local sum = 3 * (n - 1)
            for j = 1, n do sum = sum + math.min(widths[j], cap) end
            return sum
        end
        while cap > 3 and total() > room do cap = cap - 1 end
        -- Still too wide: the last columns go, and a "…" column says so.
        local more = total() > room
        if more then
            while n > 1 and total() + 4 > room do n = n - 1 end
            if total() + 4 > room then
                if room >= 5 then cap = room - 4 else n = 0 end -- no room for a column: "…" alone
            end
        end
        local lines = {}
        for i, row in ipairs(cells) do
            local out = {}
            for j = 1, n do
                local c, w, a = row[j], math.min(widths[j], cap), (align or ""):sub(j, j)
                local text = #c > w and (table.concat(c, "", 1, w - 1) .. "…") or table.concat(c)
                local pad = w - math.min(#c, w)
                if a == "r" then
                    text = (" "):rep(pad) .. text
                elseif a == "c" then
                    text = (" "):rep(floor(pad / 2)) .. text .. (" "):rep(pad - floor(pad / 2))
                else
                    text = text .. (" "):rep(pad)
                end
                out[j] = text
            end
            if more then out[n + 1] = "…" end
            lines[#lines + 1] = (table.concat(out, " │ "):gsub(" +$", ""))
            if i == 1 then
                local rule = {}
                for j = 1, n do rule[j] = ("─"):rep(math.min(widths[j], cap)) end
                if more then rule[n + 1] = "─" end
                lines[#lines + 1] = table.concat(rule, "─┼─")
            end
        end
        return lines
    end

    -- The table as game text: the header in the heading color, rules and bars dimmed.
    local function tableText(seg, room)
        local lines = UI.TableLines(type(seg.t) == "table" and seg.t or {}, seg.a, room)
        local dim, head = "|cff" .. Skin.Hex("dim"), "|cff" .. Skin.Hex("heading")
        for i, line in ipairs(lines) do
            line = line:gsub("|", "||")
            if i == 1 then
                line = head .. line:gsub("│", "|r" .. dim .. "│|r" .. head) .. "|r"
            elseif i == 2 then
                line = dim .. line .. "|r"
            else
                line = line:gsub("│", dim .. "│|r")
            end
            lines[i] = line
        end
        return table.concat(lines, "\n")
    end

    local function prose()
        local fs = messageChild:CreateFontString(nil, "OVERLAY")
        fs:SetFontObject(Skin.fonts.text)
        fs:SetJustifyH("LEFT")
        fs:SetWordWrap(true)
        fs:SetSpacing(2)
        fs.box, fs.chip = false, false -- what Release hides with a piece: none here
        return fs
    end

    local function codeBlock()
        local fs = messageChild:CreateFontString(nil, "OVERLAY")
        fs:SetFontObject(Skin.fonts.mono)
        fs:SetJustifyH("LEFT")
        fs:SetWordWrap(true)
        fs:SetNonSpaceWrap(true) -- a long path or URL breaks instead of running past the box
        fs:SetSpacing(2)
        fs.chip = false
        fs.box = Skin.Box(messageChild, { shape = "control", fill = "codeBg", ring = "line", free = true, sub = -4 })
        fs.box:SetPoint("TOPLEFT", fs, "TOPLEFT", -PAD, PAD)
        fs.box:SetPoint("BOTTOMRIGHT", fs, "BOTTOMRIGHT", PAD, -PAD)
        return fs
    end

    local function run(font)
        return function()
            local fs = messageChild:CreateFontString(nil, "OVERLAY")
            fs:SetFontObject(font)
            fs:SetWordWrap(false)
            fs.box, fs.chip = false, false
            if font == Skin.fonts.mono then
                fs.chip = messageChild:CreateTexture(nil, "BACKGROUND", nil, -2)
                fs.chip:SetTexture(WHITE)
                fs.chip:SetPoint("TOPLEFT", fs, "TOPLEFT", -CHIP, 1)
                fs.chip:SetPoint("BOTTOMRIGHT", fs, "BOTTOMRIGHT", CHIP, -1)
            end
            return fs
        end
    end
    local textRun, monoRun = run(Skin.fonts.text), run(Skin.fonts.mono)

    -- A quote: its words in the muted font beside a bar, with a button over it that goes to
    -- its source. The bar and the button go with the string (as box and chip).
    local QUOTE_INDENT = 12
    local function quoteText()
        local fs = messageChild:CreateFontString(nil, "OVERLAY")
        fs:SetFontObject(Skin.fonts.muted)
        fs:SetJustifyH("LEFT")
        fs:SetWordWrap(true)
        fs:SetSpacing(2)
        fs.box = messageChild:CreateTexture(nil, "ARTWORK")
        fs.box:SetTexture(WHITE)
        fs.box:SetPoint("TOPLEFT", fs, "TOPLEFT", -QUOTE_INDENT, 1)
        fs.box:SetPoint("BOTTOMRIGHT", fs, "BOTTOMLEFT", -QUOTE_INDENT + 3, -1)
        local b = CreateFrame("Button", nil, messageChild)
        -- Over the message's own button, which copies it.
        b:SetFrameLevel(messageChild:GetFrameLevel() + 3)
        b:SetPoint("TOPLEFT", fs, "TOPLEFT", -QUOTE_INDENT - 2, 3)
        b:SetPoint("BOTTOMRIGHT", fs, "BOTTOMRIGHT", 2, -3)
        b:SetScript("OnClick", function(self) UI.Quote.Go(self.quote) end)
        b:SetScript("OnEnter", function(self)
            Skin.Tooltip:SetOwner(self, "ANCHOR_RIGHT")
            Skin.Tooltip:AddLine(UI.Quote.Tip(self.quote))
            Skin.Tooltip:Show()
        end)
        b:SetScript("OnLeave", function() Skin.Tooltip:Hide() end)
        fs.chip = b
        return fs
    end

    -- Prose with inline code, `width` wide: each run of text or code is a string of its own,
    -- set after the one before and wrapped at spaces (anywhere, when a word is wider than
    -- the line), in a frame as tall as its lines.
    local function inlineBlock(text, width)
        local holder = take("holder", function()
            local f = CreateFrame("Frame", nil, messageChild)
            f.box, f.chip = false, false
            return f
        end)
        holder:SetWidth(width)
        -- How far down the words a quote marks start (see UI.Quote.Target), if they're here.
        holder.cited = nil
        local citedOpen = "|cff" .. Skin.Hex("cited")
        local textSize, monoSize = fontSize(Skin.fonts.text, 13), fontSize(Skin.fonts.mono, 12)
        local lineHeight = math.max(textSize, monoSize) + 5
        local space = { [false] = math.max(1, measure(Skin.fonts.text, "a a") - measure(Skin.fonts.text, "aa")), [true] = charWidth() }
        local x, row = 0, 0
        -- How wide s is drawn (spaces at its ends count, which a string's width may not).
        local function span(s, mono)
            local lead, body, trail = s:match("^( *)(.-)( *)$")
            local w = (#lead + #trail) * space[mono] + (body ~= "" and measure(mono and Skin.fonts.mono or Skin.fonts.text, body) or 0)
            return w + (mono and 2 * CHIP or 0)
        end
        -- The end of the longest start of s that fits in room: whole words, or with `anywhere`
        -- (at a line's start) as many characters as fit, one at least. nil when none fit.
        local function cut(s, mono, room, anywhere)
            local best, pos = nil, 1
            while true do
                local _, e = s:find("^ *[^ ]+", pos)
                if not e or span(s:sub(1, e), mono) > room then break end
                best, pos = e, e + 1
            end
            if best or not anywhere then return best end
            local e = 0
            repeat
                -- A doubled pipe, a color code and a character are each cut whole.
                local two = s:sub(e + 1, e + 2)
                local unit = ((two == "||" or two == "|r") and two) or s:match("^|c%x%x%x%x%x%x%x%x", e + 1)
                    or s:match("^[^\128-\191][\128-\191]*", e + 1) or s:sub(e + 1, e + 1)
                if e > 0 and span(s:sub(1, e + #unit), mono) > room then break end
                e = e + #unit
            until e >= #s
            return e
        end
        -- The color a piece of text starts in: its run's, or one a color code in an earlier
        -- piece began (bold cut over two lines), until a |r ends it.
        local active
        local function colorAfter(s)
            local plain, pos = s:gsub("||", ""), 1
            while true do
                local a, b, tag = plain:find("|([cr])", pos)
                if not a then return end
                if tag == "r" then
                    active, pos = nil, b + 1
                else
                    local code = plain:match("^|c%x%x%x%x%x%x%x%x", a)
                    if code then active = code end
                    pos = code and a + #code or b + 1
                end
            end
        end
        local function put(s, mono, color)
            local lead, body = s:match("^( *)(.-) *$")
            if body ~= "" then
                local fs = take(mono and "mono" or "text", mono and monoRun or textRun)
                local start = active or ""
                fs:SetText(color and (color .. start .. body .. "|r") or (start .. body))
                if not rawget(holder, "cited") and (color == citedOpen or (start .. body):find(citedOpen, 1, true)) then holder.cited = row * lineHeight end
                colorAfter(body)
                local size = mono and monoSize or textSize
                fs:SetPoint("TOPLEFT", holder, "TOPLEFT", x + #lead * space[mono] + (mono and CHIP or 0),
                    -row * lineHeight - floor((lineHeight - size) / 2))
                if fs.chip then
                    fs.chip:SetVertexColor(Skin.Color("codeBg"))
                    fs.chip:Show()
                end
            end
            x = x + span(s, mono)
        end
        local function flowRun(s, mono)
            -- A run in one color (code too, while a quote's words are marked) keeps it on
            -- every line it wraps to.
            local color
            local c, inner = s:match("^(|c%x%x%x%x%x%x%x%x)(.*)|r$")
            if c and not inner:gsub("||", ""):find("|[cr]") then color, s = c, inner end
            while s ~= "" do
                local e = cut(s, mono, width - x, x == 0)
                if e then
                    put(s:sub(1, e), mono, color)
                    s = s:sub(e + 1)
                end
                -- Only spaces left: the gap before the next run, not a reason for a new line.
                if not s:find("[^ ]") then
                    x = x + #s * space[mono]
                    break
                end
                x, row = 0, row + 1
                s = s:gsub("^ +", "")
            end
        end
        -- A pull request the message names: its number, colored by its state and opening it
        -- when clicked, as in the header, on its line or the next.
        local function flowMention(pr)
            local w = math.ceil(measure(Skin.fonts.text, pr.n)) + 2
            if x > 0 and x + w > width then x, row = 0, row + 1 end
            local link = take("mention", function()
                local b = PullRequests.NewLink(messageChild, function() return selected.env, selected.id end)
                b.label:SetFontObject(Skin.fonts.text)
                -- Over the message's own button.
                b:SetFrameLevel(messageChild:GetFrameLevel() + 3)
                b.box, b.chip = false, false
                return b
            end)
            PullRequests.SetLink(link, pr)
            link:SetWidth(w)
            link:SetHeight(lineHeight)
            link:SetPoint("TOPLEFT", holder, "TOPLEFT", x, -row * lineHeight)
            x = x + w
        end
        -- Prose, with the pull requests it names as links.
        local function flowProse(s)
            local color
            local c, inner = s:match("^(|c%x%x%x%x%x%x%x%x)(.*)|r$")
            if c and not inner:gsub("||", ""):find("|[cr]") then color, s = c, inner end
            local pos = 1
            while true do
                local a, b, pr = PullRequests.FindMention(s, pos)
                if not a then break end
                flowRun(color and (color .. s:sub(pos, a - 1) .. "|r") or s:sub(pos, a - 1), false)
                flowMention(pr)
                pos = b + 1
            end
            flowRun(color and (color .. s:sub(pos) .. "|r") or s:sub(pos), false)
            active = nil
        end
        local firstLine = true
        for line in (text .. "\n"):gmatch("(.-)\n") do
            if not firstLine then x, row = 0, row + 1 end
            firstLine = false
            for plain, code in (line .. "\1\2"):gmatch("(.-)\1(.-)\2") do
                flowProse(plain)
                flowRun((code:gsub("\1", "")), true)
                active = nil
            end
        end
        holder:SetHeight((row + 1) * lineHeight)
        return holder
    end

    -- Lays the segments out as one message, yours in a bubble (as wide as its widest piece
    -- needs) or the agent's at the full width. Returns where it starts and ends ({ region,
    -- inset, left inset }) and its width, or nothing when no segment could be drawn.
    -- `marks` = { [segment] = ranges } in the cited color (see UI.Quote); Mono.placed then
    -- holds the region each segment was drawn in.
    function Mono.Place(segments, mine, marks)
        local full = messageWidth() - 8
        local most = mine and floor(full * 0.75) or full
        local cw = charWidth()
        local width = full
        if mine then
            width = 40
            for _, seg in ipairs(segments) do
                local w = 0
                if type(seg) == "string" then
                    w = widestLine(Skin.fonts.text, (seg:gsub("[\1\2]", "")))
                elseif type(seg) == "table" and seg.c then
                    w = widestLine(Skin.fonts.mono, (tostring(seg.c):gsub("|", "||"))) + 2 * PAD
                elseif type(seg) == "table" and seg.t then
                    w = widestLine(Skin.fonts.mono, tableText(seg, floor((most - 2 * PAD - 2) / cw))) + 2 * PAD
                elseif type(seg) == "table" and type(seg.q) == "string" then
                    w = widestLine(Skin.fonts.muted, (seg.q:gsub("|", "||"))) + QUOTE_INDENT
                    if type(seg.cm) == "string" then w = math.max(w, widestLine(Skin.fonts.text, (seg.cm:gsub("|", "||")))) end
                end
                width = math.max(width, math.ceil(w + 1))
            end
            width = math.min(width, most)
        end
        -- What runs and table columns are fitted to (some width, should the window claim none).
        local room = width > 20 and width or 120
        local x = mine and (full + 4 - width - SIZE.bubbleX) or 4
        local first, last
        local cited = Skin.Hex("cited")
        Mono.placed = {}
        local blocks = 0
        for n, seg in ipairs(segments) do
            local region, inset, dx
            local ranges = marks and marks[n]
            if type(seg) == "string" and ranges then seg = UI.Quote.Mark(seg, ranges, cited) end
            -- Each code block drawn gets a copy icon at its box's top right (UI.Copy.ForItem):
            -- its number among the message's blocks, and its code as the copy box shows it.
            if type(seg) == "table" and seg.c then
                blocks = blocks + 1
            end
            if type(seg) == "string" and (seg:find("\1", 1, true) or PullRequests.FindMention(seg)) then
                region, inset = inlineBlock(seg, room), 0
            elseif type(seg) == "string" then
                region, inset = take("prose", prose), 0
                region:SetWidth(width)
                region:SetText(seg)
            elseif type(seg) == "table" and (seg.c or seg.t) then
                region, inset = take("code", codeBlock), PAD
                region:SetWidth(width - 2 * PAD)
                region:SetText((seg.c and ranges and UI.Quote.MarkPlain(tostring(seg.c), ranges, cited))
                    or (seg.c and (tostring(seg.c):gsub("|", "||"))) or tableText(seg, floor((room - 2 * PAD - 2) / cw)))
                region.box:Show()
            elseif type(seg) == "table" and type(seg.q) == "string" then
                region, inset, dx = take("quote", quoteText), 0, QUOTE_INDENT
                region:SetWidth(math.max(20, width - QUOTE_INDENT))
                region:SetText((seg.q:gsub("|", "||")))
                region.box:SetVertexColor(Skin.Color((seg.file or seg.i or seg.ea or seg.th) and "accent" or "dim"))
                region.box:Show()
                region.chip.quote = seg
                region.chip:Show()
            end
            if region then
                if type(seg) == "table" and seg.c then
                    -- A block at the message's top leaves room for the message's own icon, as wide as
                    -- it gets (the word "Copy", until WoW has restarted with its glyph).
                    Mono.codes[#Mono.codes + 1] = { b = blocks, k = type(seg.k) == "string" and seg.k or false, text = (tostring(seg.c):gsub("|", "||")),
                        at = { "TOPRIGHT", region, "TOPRIGHT", PAD - 4 - (first == nil and 46 or 0), PAD - 4 } }
                end
                if not first and mine then flow.gap = flow.gap + SIZE.bubbleY end
                flow.gap = flow.gap + inset
                place(region, x + inset + (dx or 0), inset + (dx and 6 or 10))
                first = first or { region, inset, (dx or 0) + inset }
                last = { region, inset, (dx or 0) + inset }
                Mono.placed[n] = region
                -- Your comment on it, under it.
                if dx and type(seg.cm) == "string" and seg.cm ~= "" then
                    local comment = take("prose", prose)
                    comment:SetWidth(width)
                    comment:SetText((seg.cm:gsub("|", "||")))
                    place(comment, x, 10)
                    last = { comment, 0 }
                end
            end
        end
        if not first then return end
        flow.gap = (last[2] or 0) + 18 + (mine and SIZE.bubbleY or 0)
        return first, last, width
    end
end

-- The bubble, the button and the hover tint go around a message from the top left of its
-- first piece to the bottom of its last, `width` wide (a piece inset by its padding; a quote
-- further from the left, beside its bar: firstDx and lastDx).
local function anchorMessage(fs, first, firstInset, last, lastInset, width, firstDx, lastDx)
    firstDx, lastDx = firstDx or firstInset, lastDx or lastInset
    local function around(region, left, top, right, bottom)
        region:ClearAllPoints()
        region:SetPoint("TOPLEFT", first, "TOPLEFT", -firstDx - left, firstInset + top)
        region:SetPoint("BOTTOMRIGHT", last, "BOTTOMLEFT", width - lastDx + right, -lastInset - bottom)
    end
    around(fs.bubble, SIZE.bubbleX, SIZE.bubbleY, SIZE.bubbleX, SIZE.bubbleY)
    around(fs.hit, 4, 4, 4, 4)
    around(fs.hover, 6, 5, 6, 5)
end

-- A message: yours in a bubble against the right edge, as wide as its text needs up to
-- three quarters of the conversation; the agent's the full width. With segments (a message
-- with code or a table), it is drawn from those, piece by piece.
-- `marks`: what to put in the cited color, as Mono.Place takes it (0 for the text).
local function placeMessage(fs, text, mine, segments, marks)
    local full = messageWidth() - 8
    Mono.codes = {}
    fs:SetFontObject(Skin.fonts.text)
    fs.bubble:SetShown(mine)
    -- Naming one of the thread's pull requests, it is laid out run by run, the link a run.
    if type(segments) ~= "table" and PullRequests.FindMention(text) then
        segments = { text }
        if marks and marks[0] then marks = { marks[0] } end
    end
    if type(segments) == "table" and #segments > 0 then
        local first, last, width = Mono.Place(segments, mine, marks)
        if first then
            fs:Hide()
            anchorMessage(fs, first[1], first[2], last[1], last[2], width, first[3], last[3])
            return
        end
    end
    if marks and marks[0] then text = UI.Quote.Mark(text, marks[0], Skin.Hex("cited")) end
    local width = full
    if mine then
        local most = floor(full * 0.75)
        fs:SetWidth(most)
        fs:SetText(text)
        width = math.min(most, math.ceil((fs:GetStringWidth() or most) + 1))
        if width < 40 then width = 40 end
        fs:SetWidth(width)
        flow.gap = flow.gap + SIZE.bubbleY
        place(fs, full + 4 - width - SIZE.bubbleX, 18 + SIZE.bubbleY)
    else
        fs:SetWidth(full)
        fs:SetText(text)
        place(fs, 4, 18)
    end
    anchorMessage(fs, fs, 0, fs, 0, width)
end

-- A task the agent delegated, on a card as T3 draws it: its title, with its status (and
-- the time it ended) on the right, and the start of its result below, in the muted font.
-- d = { t = title, s = status, at = when it ended, b = result }, from the companion.
local function placeCard(fs, d)
    local pad = SIZE.card
    local inner = messageWidth() - 8 - 2 * pad
    if not rawget(fs, "card") then
        fs.card = Skin.Box(messageChild, { shape = "panel", fill = "card", ring = "border", free = true, sub = -8 })
        fs.head = messageChild:CreateFontString(nil, "OVERLAY")
        fs.head:SetFontObject(Skin.fonts.strong)
        fs.head:SetJustifyH("LEFT")
        fs.head:SetWordWrap(true)
        fs.state = messageChild:CreateFontString(nil, "OVERLAY")
        fs.state:SetFontObject(Skin.fonts.small)
        fs.state:SetJustifyH("RIGHT")
        fs.state:SetWordWrap(false)
    end
    fs.bubble:Hide()
    local s = STATUS[d.s] or { tostring(d.s or "?"), "a0a0a0" }
    local ended = d.s ~= "running" and type(d.at) == "number" and d.at > 0 and type(date) == "function"
    fs.state:SetText(format("|cff%s%s|r%s", WORKING[d.s] and Skin.Hex("muted") or s[2], s[1], ended and ("  " .. date("%H:%M", d.at)) or ""))
    fs.head:SetWidth(math.max(40, inner - math.ceil(fs.state:GetStringWidth() or 0) - 12))
    fs.head:SetText(type(d.t) == "string" and d.t or "Delegated task")
    local body = type(d.b) == "string" and d.b ~= "" and d.b or nil
    flow.gap = flow.gap + pad
    place(fs.head, 4 + pad, body and 6 or (pad + 18))
    fs.state:ClearAllPoints()
    fs.state:SetPoint("TOPRIGHT", fs.head, "TOPLEFT", inner, 0)
    fs.state:Show()
    local last = fs.head
    if body then
        fs:SetFontObject(Skin.fonts.muted)
        fs:SetWidth(inner)
        fs:SetText(body)
        place(fs, 4 + pad, pad + 18)
        last = fs
    else
        fs:Hide()
    end
    fs.card:ClearAllPoints()
    fs.card:SetPoint("TOPLEFT", fs.head, "TOPLEFT", -pad, pad)
    fs.card:SetPoint("BOTTOMRIGHT", last, "BOTTOMLEFT", inner + pad, -pad)
    fs.card:Show()
    anchorMessage(fs, fs.head, 0, last, 0, inner)
end

-- The files a finished turn changed, on a card as T3 draws it under the turn's last
-- message: how many, with the lines added and removed, then a line a file (its name, then
-- its folder dimmed, its own counts on the right). A big diff lists a few and counts the
-- rest. cf = { n, a, d (no a or d: not all were read, and cut = 1), f = { { p, a, d } },
-- more = files not listed }, from the companion; its copy icon copies the list (item.x).
local Changes = { ADDED = "40c040", REMOVED = "ff4040" }

-- A count as T3 writes it: 999, 1.2k, 12k, 1.5m.
function Changes.Count(n)
    n = tonumber(n) or 0
    local function short(value, unit)
        return (value < 10 and format("%.1f", value) or format("%d", floor(value + 0.5))):gsub("%.0$", "") .. unit
    end
    if n < 1000 then return tostring(n) end
    if n < 999500 then return short(n / 1000, "k") end
    return short(n / 1000000, "m")
end

function Changes.Stat(a, d)
    return format("|cff%s+%s|r |cff%s-%s|r", Changes.ADDED, Changes.Count(a), Changes.REMOVED, Changes.Count(d))
end

function Changes.Hide(fs)
    for _, row in ipairs(rawget(fs, "fileRows") or {}) do
        row.name:Hide()
        row.stat:Hide()
    end
end

local function placeChanges(fs, cf)
    local pad = SIZE.card
    local inner = messageWidth() - 8 - 2 * pad
    if not rawget(fs, "card") then
        fs.card = Skin.Box(messageChild, { shape = "panel", fill = "card", ring = "border", free = true, sub = -8 })
        fs.head = messageChild:CreateFontString(nil, "OVERLAY")
        fs.head:SetFontObject(Skin.fonts.strong)
        fs.head:SetJustifyH("LEFT")
        fs.head:SetWordWrap(true)
        fs.state = messageChild:CreateFontString(nil, "OVERLAY")
        fs.state:SetFontObject(Skin.fonts.small)
        fs.state:SetJustifyH("RIGHT")
        fs.state:SetWordWrap(false)
    end
    fs.fileRows = rawget(fs, "fileRows") or {}
    fs.bubble:Hide()
    fs.state:Hide()
    local n, cut = tonumber(cf.n) or 0, cf.cut == 1
    local plus = cut and "+" or ""
    local head = format("%d%s changed file%s", n, plus, (n == 1 and not cut) and "" or "s")
    local a, d = tonumber(cf.a), tonumber(cf.d)
    if a and d and (a > 0 or d > 0) then head = head .. "  " .. Changes.Stat(a, d) end
    fs.head:SetWidth(inner)
    fs.head:SetText(head)
    flow.gap = flow.gap + pad
    place(fs.head, 4 + pad, 8)
    local last = fs.head
    local dim = Skin.Hex("dim")
    for i, file in ipairs(type(cf.f) == "table" and cf.f or {}) do
        local row = fs.fileRows[i]
        if not row then
            row = { name = messageChild:CreateFontString(nil, "OVERLAY"), stat = messageChild:CreateFontString(nil, "OVERLAY") }
            row.name:SetFontObject(Skin.fonts.text)
            row.name:SetJustifyH("LEFT")
            row.name:SetWordWrap(false)
            row.stat:SetFontObject(Skin.fonts.small)
            row.stat:SetJustifyH("RIGHT")
            row.stat:SetWordWrap(false)
            fs.fileRows[i] = row
        end
        -- The name first, so a long folder is what gets cut short.
        local path = tostring(file.p or "")
        local folder, name = path:match("^(.*)[/\\]([^/\\]+)$")
        row.name:SetText(folder and format("%s  |cff%s%s|r", name, dim, folder) or path)
        row.stat:SetText(Changes.Stat(file.a, file.d))
        local statWidth = math.ceil(row.stat:GetStringWidth() or 0) + 1
        row.stat:SetWidth(statWidth)
        row.name:SetWidth(math.max(40, inner - statWidth - 12))
        place(row.name, 4 + pad, 4)
        row.stat:ClearAllPoints()
        row.stat:SetPoint("TOPRIGHT", row.name, "TOPLEFT", inner, 0)
        row.stat:Show()
        last = row.name
    end
    local more = tonumber(cf.more) or 0
    if more > 0 then
        fs:SetFontObject(Skin.fonts.muted)
        fs:SetWidth(inner)
        fs:SetText(format("%d%s more file%s", more, plus, (more == 1 and not cut) and "" or "s"))
        place(fs, 4 + pad, 4)
        last = fs
    else
        fs:Hide()
    end
    flow.gap = pad + 18
    fs.card:ClearAllPoints()
    fs.card:SetPoint("TOPLEFT", fs.head, "TOPLEFT", -pad, pad)
    fs.card:SetPoint("BOTTOMRIGHT", last, "BOTTOMLEFT", inner + pad, -pad)
    fs.card:Show()
    anchorMessage(fs, fs.head, 0, last, 0, inner)
end

-- ---------------------------------------------------------------- pictures
do
    local IMG = "Interface\\AddOns\\T3WoW\\img\\"
    local PASTED_MAX_WIDTH, PASTED_MAX_HEIGHT = 360, 200
    local function path(im) return format("%s%04d.tga", IMG, im.f) end

    -- Screen pixels per UI unit of `region`: a picture fits the conversation pixel for pixel
    -- when it can, and is scaled down to its width when it can't.
    local function pixelsPerUnit(region)
        local _, height = GetPhysicalScreenSize()
        local scale = region.GetEffectiveScale and region:GetEffectiveScale() or 1
        if type(height) ~= "number" or height <= 0 or type(scale) ~= "number" or scale <= 0 then return 1 end
        return height / 768 * scale
    end

    -- The size a picture `w` x `h` pixels is drawn at: `scale` times its own size (1 when
    -- left out), at most `room` wide.
    local function fit(im, room, region, scale)
        local w, h = tonumber(im.w) or 0, tonumber(im.h) or 0
        if w <= 0 or h <= 0 then return end
        local width = math.min(room, (scale or 1) * w / pixelsPerUnit(region))
        return width, width * h / w
    end

    function Pictures.Release()
        for _, texture in ipairs(Pictures.pool) do texture:Hide() end
        Pictures.used = 0
    end

    -- Draws a message that is a picture in the flow, yours against the right edge;
    -- false when it can't be one (then the message's text is drawn instead).
    function Pictures.Place(fs, im, mine)
        if type(im) ~= "table" or type(im.f) ~= "number" then return false end
        local full = messageWidth() - 8
        local width, height = fit(im, full, messageChild)
        if not width then return false end
        -- An image you pasted stays small in the conversation; a click enlarges it.
        if im.sm then
            local shrink = math.min(1, PASTED_MAX_WIDTH / width, PASTED_MAX_HEIGHT / height)
            width, height = width * shrink, height * shrink
        end
        local n = (Pictures.used or 0) + 1
        Pictures.used = n
        local texture = Pictures.pool[n]
        if not texture then
            texture = messageChild:CreateTexture(nil, "ARTWORK")
            Pictures.pool[n] = texture
        end
        texture:SetTexture(path(im))
        texture:SetSize(width, height)
        fs:Hide()
        fs.bubble:Hide()
        place(texture, mine and (full + 4 - width) or 4, 18)
        anchorMessage(fs, texture, 0, texture, 0, width)
        return true
    end

    -- Where a picture couldn't be loaded (its file was emptied, by a reinstall say): a small
    -- card saying so, yours against the right edge. A video's still plays from it.
    function Pictures.Lost(fs, mine, video)
        local PAD, ICON, GAP = 8, 16, 6
        if not rawget(fs, "lostBox") then
            fs.lostBox = Skin.Box(messageChild, { shape = "panel", fill = "card", ring = "border", free = true, sub = -8 })
            fs.lostIcon = Skin.Glyph(messageChild, "image-off", ICON, "muted", "OVERLAY")
        end
        local icon = fs.lostIcon
        local full = messageWidth() - 8
        fs.bubble:Hide()
        fs:SetFontObject(Skin.fonts.muted)
        fs:SetWidth(full)
        fs:SetText(video and "Video preview couldn't be loaded" or "Image couldn't be loaded")
        local textWidth = math.ceil(fs:GetStringWidth() or 0) + 1
        fs:SetWidth(textWidth)
        local width = PAD + ICON + GAP + textWidth + PAD
        flow.gap = flow.gap + PAD
        place(icon, (mine and (full + 4 - width) or 4) + PAD, PAD + 18)
        -- The game finds a new file only when it starts: one started before this version
        -- draws no icon rather than a square. Faded, not hidden: the text hangs from it.
        local file = not icon.GetTextureFilePath or icon:GetTextureFilePath()
        icon:SetAlpha((file ~= nil and file ~= "") and 1 or 0)
        fs:ClearAllPoints()
        fs:SetPoint("LEFT", icon, "RIGHT", GAP, 0)
        fs:Show()
        fs.lostBox:ClearAllPoints()
        fs.lostBox:SetPoint("TOPLEFT", icon, "TOPLEFT", -PAD, PAD)
        fs.lostBox:SetPoint("BOTTOMRIGHT", icon, "BOTTOMLEFT", width - PAD, -PAD)
        fs.lostBox:Show()
        -- A video's still plays from it.
        anchorMessage(fs, icon, PAD, icon, PAD, width)
    end

    -- Audio a message embeds (`pl` = { k, n }): a small card with a play mark and its file's
    -- name, yours against the right edge. The game can't play it; a click asks the companion to.
    function Pictures.Audio(fs, play, mine)
        local PAD, ICON, GAP = 8, 16, 6
        if not rawget(fs, "audioBox") then
            fs.audioBox = Skin.Box(messageChild, { shape = "panel", fill = "card", ring = "border", free = true, sub = -8 })
            fs.audioIcon = Skin.Glyph(messageChild, "play", ICON, "accent", "OVERLAY")
        end
        local icon = fs.audioIcon
        local full = messageWidth() - 8
        fs.bubble:Hide()
        fs:SetFontObject(Skin.fonts.text)
        -- One line, cut short in a narrow window: the card is as tall as its mark.
        local room = math.max(20, full - PAD - ICON - GAP - PAD)
        fs:SetWordWrap(false)
        fs:SetWidth(room)
        fs:SetText(tostring(play.n or "Audio"))
        local textWidth = math.min(room, math.ceil(fs:GetStringWidth() or 0) + 1)
        fs:SetWidth(textWidth)
        local width = PAD + ICON + GAP + textWidth + PAD
        flow.gap = flow.gap + PAD
        place(icon, (mine and (full + 4 - width) or 4) + PAD, PAD + 18)
        -- The game finds a new file only when it starts: one started before this version
        -- draws no mark rather than a square. Faded, not hidden: the text hangs from it.
        local file = not icon.GetTextureFilePath or icon:GetTextureFilePath()
        icon:SetAlpha((file ~= nil and file ~= "") and 1 or 0)
        fs:ClearAllPoints()
        fs:SetPoint("LEFT", icon, "RIGHT", GAP, 0)
        fs:Show()
        fs.audioBox:ClearAllPoints()
        fs.audioBox:SetPoint("TOPLEFT", icon, "TOPLEFT", -PAD, PAD)
        fs.audioBox:SetPoint("BOTTOMRIGHT", icon, "BOTTOMLEFT", width - PAD, -PAD)
        fs.audioBox:Show()
        anchorMessage(fs, icon, PAD, icon, PAD, width)
    end

    -- Asks the companion to play a video or audio of the open thread (`pl.k` names it): a
    -- video opens in the computer's player, audio plays there, and the same audio again stops.
    function Pictures.Play(play)
        if not selected or selected.new then return end
        local s = ns.Link.Send({ t = "play", e = selected.env, id = selected.id, k = play.k })
        if s then awaiting[s] = { kind = "play", at = GetTime() } end
        UI.Notice(play.v and "Opening the video on your computer…" or "Asking your computer…")
    end

    -- A picture enlarged over the screen, up to twice its own size; a click or Escape
    -- closes it.
    local zoom, typingIn
    function Pictures.Zoom(im)
        if not zoom then
            zoom = CreateFrame("Button", "T3WoWPictureZoom", UIParent)
            zoom:SetAllPoints(UIParent)
            zoom:SetFrameStrata("FULLSCREEN_DIALOG")
            zoom:EnableMouse(true)
            local shade = zoom:CreateTexture(nil, "BACKGROUND")
            shade:SetAllPoints()
            shade:SetColorTexture(0, 0, 0, 0.85)
            zoom.picture = zoom:CreateTexture(nil, "ARTWORK")
            zoom.picture:SetPoint("CENTER")
            local help = zoom:CreateFontString(nil, "OVERLAY")
            help:SetFontObject(Skin.fonts.small)
            help:SetPoint("BOTTOM", 0, 24)
            help:SetText("Click or press Escape to close.")
            zoom:SetScript("OnClick", function(self) self:Hide() end)
            -- Back to the box you were typing in, once it closes.
            zoom:SetScript("OnHide", function()
                local box = typingIn
                typingIn = nil
                if box and frame:IsShown() then box:SetFocus() end
            end)
            popupTakesEscape(zoom)
            zoom:Hide()
        end
        local room = math.min(UIParent:GetWidth() * 0.92, (UIParent:GetHeight() * 0.88) * (tonumber(im.w) or 1) / math.max(1, tonumber(im.h) or 1))
        local width, height = fit(im, room, zoom, 2)
        if not width then return end
        zoom.picture:SetTexture(path(im))
        zoom.picture:SetSize(width, height)
        -- A box being typed in would take the Escape meant for the picture.
        typingIn = GetCurrentKeyBoardFocus and GetCurrentKeyBoardFocus() or nil
        if typingIn then typingIn:ClearFocus() end
        zoom:Show()
    end
end

local newPanel = CreateFrame("Frame", nil, right)
newPanel:SetPoint("TOPLEFT", 18, -SIZE.header - 12)
newPanel:SetPoint("BOTTOMRIGHT", -26, SIZE.composer)
local newHelp = newPanel:CreateFontString(nil, "OVERLAY")
newHelp:SetFontObject(Skin.fonts.muted)
newHelp:SetPoint("TOPLEFT", 4, -8)
newHelp:SetPoint("RIGHT", -4, 0)
newHelp:SetJustifyH("LEFT")
-- The project dropdown; its list is the machine's picked under the message box.
local function composing() return selected ~= nil and selected.new end
-- As in T3: the question over the project, over the message box, all in the middle
-- (placed by Selectors.PlaceBox, once the box exists).
newPanel.heading = newPanel:CreateFontString(nil, "OVERLAY")
newPanel.heading:SetFontObject(Skin.fonts.hero)
newPanel.heading:SetText("What should we work on?")
local projectMenu = dropdown(newPanel, "T3WoWProjectMenu", 240, {
    entries = function()
        local list = { { text = "No project" } }
        local projects = composing() and UI.ProjectsFor(envIndexById(selected.env)) or {}
        for _, p in ipairs(projects) do list[#list + 1] = { text = p.t, value = p.id } end
        if #projects == 0 then list[2] = { text = "No projects on this machine", note = true } end
        return list
    end,
    isSelected = function(id) return composing() and selected.project == id end,
    pick = function(id)
        if not composing() then return end
        -- A project picked again keeps the workspace chosen for it; another starts at its default.
        if selected.project ~= id then
            selected.project, selected.worktree = id, false
            for _, p in ipairs(UI.ProjectsFor(envIndexById(selected.env))) do
                if p.id == id then selected.worktree = p.w == true end
            end
        end
        UI.Refresh()
    end,
})
-- The New Thread composer's project, if it is still listed.
local function selectedProject()
    for _, p in ipairs(UI.ProjectsFor(envIndexById(selected.env))) do
        if p.id == selected.project then return p end
    end
end

-- Where a project's thread runs, as T3 asks: a new worktree (from the checkout's current
-- branch) or the project's checkout itself. A scratch thread has neither, so it's hidden.
-- A project that isn't a Git repository (nr) has no worktrees: T3 refuses one, and its
-- window offers only the folder.
local WORKSPACE_NAME = { worktree = "New worktree", checkout = "Current checkout" }
function UI.InWorktree()
    local p = selectedProject()
    return selected.worktree == true and not (p and p.nr)
end
local workspaceMenu = dropdown(newPanel, "T3WoWWorkspaceMenu", 200, {
    entries = function()
        local p = composing() and selectedProject()
        if p and p.nr then
            return { { text = WORKSPACE_NAME.checkout, value = "checkout" }, { text = "New worktree needs a Git repository", note = true } }
        end
        return { { text = WORKSPACE_NAME.checkout, value = "checkout" }, { text = WORKSPACE_NAME.worktree, value = "worktree" } }
    end,
    isSelected = function(mode)
        return composing() and (UI.InWorktree() and "worktree" or "checkout") == mode
    end,
    pick = function(mode)
        if not composing() then return end
        selected.worktree = mode == "worktree"
        UI.Refresh()
    end,
})

function UI.ProjectsFor(envIndex)
    local list = {}
    for _, p in ipairs(inbox and inbox.projects or {}) do
        if p.e == envIndex then list[#list + 1] = p end
    end
    table.sort(list, function(a, b) return a.t:lower() < b.t:lower() end)
    return list
end

-- A thread opens scrolled to its latest message. The messages arrive a moment after the
-- click, so the wish is kept until they are drawn.
local scrollToEnd = false
-- The scroll child is as tall as what is laid out in it, measured from where the game put
-- the last piece (nil while the game can't say yet).
local function contentHeight()
    local top, bottom = messageChild:GetTop(), flow.last and flow.last:GetBottom()
    -- The space under the last piece counts: a bubble or the question's card reaches into it.
    if top and bottom then return math.max(top - bottom + math.max(8, flow.gap or 0), 1) end
    if not flow.last then return math.max(flow.gap or 0, 1) end
end

-- The child's height as last set, and the offsets the conversation can scroll through.
-- Both are kept here: the game's own range can lag a frame behind a new height, and an
-- offset set from a stale range scrolled a short thread past its end, into empty space.
local childHeight = 1
local function scrollRange() return math.max(0, childHeight - (messageScroll:GetHeight() or 0)) end

-- Scrolls to the end, or keeps the offset within the conversation, with the scroll bar in step.
local function applyScroll(toEnd)
    local range = scrollRange()
    local bar = messageScroll.ScrollBar
    if type(bar) == "table" and bar.SetMinMaxValues then bar:SetMinMaxValues(0, range) end
    local offset = messageScroll:GetVerticalScroll() or 0
    if toEnd or offset > range then messageScroll:SetVerticalScroll(toEnd and range or math.min(offset, range)) end
end

local function setChildHeight(height)
    childHeight = height
    messageChild:SetHeight(height)
    messageScroll:UpdateScrollChildRect()
end

-- Sizes the conversation to what is laid out, then, if asked, scrolls to its end.
local function fit(stickToBottom)
    local height = contentHeight()
    if height then setChildHeight(height) end
    applyScroll(stickToBottom)
end

-- Text is laid out after it is set, and again once a font that was still loading arrives,
-- so the height measured while drawing can be a previous message's. Every frame the
-- conversation is shown, it is measured again: a new height resizes it, and a view that
-- was at the end stays there; one scrolled up keeps its place, within the conversation.
local settle = CreateFrame("Frame", nil, messageScroll)
settle:SetScript("OnUpdate", function()
    local height = contentHeight()
    if height and math.abs(height - childHeight) > 0.5 then
        local atEnd = (messageScroll:GetVerticalScroll() or 0) >= scrollRange() - 8
        setChildHeight(height)
        applyScroll(atEnd)
    elseif (messageScroll:GetVerticalScroll() or 0) > scrollRange() + 0.5 then
        applyScroll(false)
    end
end)

-- ---------------------------------------------------------------- questions from the agent
-- A question the agent is waiting on shows at the end of the conversation: one button per
-- option (they toggle when several may be picked) and Send answer. Text typed in the box
-- answers it too, in your own words, or goes with a pick as a note. Approvals can't be answered from here: T3's tools
-- don't allow it, so the window says to answer them in T3.
local askStrings, askButtons = {}, {}
local askState = { k = nil, picks = {} }
local setPlaceholder -- set with the composer below
local renderView -- defined below; the option buttons redraw through it
-- While the resize grip is held, `Sizing.from` holds where the drag started (see resizing).
local Sizing = {}

local function pendingAsk()
    local view = inbox and inbox.view
    if isSelectedView(view) and view.ask then return view.ask end
end

-- Sends the picks, and typed text for the first question without a pick that takes words (the
-- first one that needs an answer, when there is one): as in T3, words never answer a question
-- that takes only its options (q.c false, an ACP agent's choice with no free-text field). With
-- every question picked, the text goes with the last one's pick as a note ({ picks..., text }),
-- never dropped: where that one takes only its options, nothing goes and the text stays. A
-- multi-select left with nothing checked answers none, as in T3, unless it's required (q.r
-- true), and a single-select T3 marks optional (q.r false) may be left alone, as T3 skips it.
-- As in T3, it goes only once each question that needs a pick has one, or the typed text. The
-- companion turns the indexes back into T3's ids and labels.
-- Returns true when it used the input.
local function sendAnswer(text)
    local ask = pendingAsk()
    if not ask then return false end
    local why = blockedReason("answer")
    if why then
        UI.Notice(why)
        return false -- what you typed stays
    end
    -- Whether a question left alone holds the answer back.
    local function askNeedsPick(q)
        return q.r == true or (not q.m and q.r ~= false)
    end
    local function takesWords(q)
        return q.c ~= false
    end
    local answers, typedUsed, needsPick, needsOption = {}, false, false, false
    local typed = text and text ~= ""
    local lists, typedFor = {}, nil
    for qi, q in ipairs(ask.qs or {}) do
        local list = {}
        for oi = 1, #(q.o or {}) do
            if askState.picks[qi] and askState.picks[qi][oi] then list[#list + 1] = oi end
        end
        lists[qi] = list
        -- The text answers the first unpicked question that takes words and needs an answer,
        -- else the first unpicked one that takes words.
        if typed and #list == 0 and takesWords(q) and (not typedFor or (not askNeedsPick(ask.qs[typedFor]) and askNeedsPick(q))) then
            typedFor = qi
        end
    end
    for qi, q in ipairs(ask.qs or {}) do
        local list = lists[qi]
        if #list > 0 then
            answers[qi] = q.m and list or list[1]
        elseif qi == typedFor then
            answers[qi] = text
            typedUsed = true
        else
            answers[qi] = false -- keeps the list in step with the questions
            if askNeedsPick(q) then
                needsPick = true
                needsOption = needsOption or not takesWords(q)
            end
        end
    end
    if needsPick then
        UI.Notice(needsOption and "Pick an answer." or "Pick an answer, or type one below.")
        return false -- what you typed stays
    end
    local last = #(ask.qs or {})
    if typed and not typedUsed and last > 0 then
        if not takesWords(ask.qs[last]) then
            UI.Notice(last == 1 and "This question takes only its options, as in T3: clear the box to send."
                or "Typed words can't go with these answers, as in T3: clear the box to send.")
            return false -- what you typed stays
        end
        local picks = answers[last]
        local note = type(picks) == "table" and { unpack(picks) } or { picks }
        note[#note + 1] = text
        answers[last], typedUsed = note, true
    end
    local command = { t = "answer", e = selected.env, id = selected.id, k = ask.k, a = answers }
    local fits, why = ns.Link.Fits(command)
    if not fits then
        UI.Notice(why or "That answer is too long to send from the game: shorten it.")
        return false -- what you typed stays
    end
    local s = ns.Link.Send(command)
    if s then awaiting[s] = { kind = "answer", text = typedUsed and text or nil, at = GetTime() } end
    askState.sent, askState.sentAt = ask.k, GetTime()
    UI.Notice("Sending your answer…")
    return true
end

-- Brings T3 to the front on a thread: the companion opens T3's own link for it.
local function openInT3(threadId, envId)
    ns.Link.Send({ t = "t3", e = envId or "", id = threadId or "" })
    UI.Notice("Opening T3…")
end

-- The open thread's project's saved scripts (view.scr: { id, n }), at the top right of the
-- header. T3's tools can't run one, so picking it asks the thread's agent to, which is not
-- what T3's own dropdown does: the list and the tooltip say so.
do
    local WIDTH_SCRIPTS = 92
    -- What the title gives up for the button: the pull requests under it stay at the edge.
    PullRequests.titleInset = 0
    local function openScripts()
        local view = inbox and inbox.view
        return isSelectedView(view) and view.scr or {}
    end
    -- The open thread is on a machine whose scripts T3's tools don't tell (view.sna).
    local function unavailable()
        local view = inbox and inbox.view
        return isSelectedView(view) and view.sna == true
    end
    local menu = dropdown(right, "T3WoWScriptsMenu", WIDTH_SCRIPTS, {
        entries = function()
            if unavailable() then return { { text = "Not available for threads on another machine", note = true } } end
            local list = { { text = "Asks this thread's agent, not T3's terminal", note = true } }
            for _, script in ipairs(openScripts()) do
                list[#list + 1] = { text = script.n, value = script }
            end
            return list
        end,
        isSelected = function() return false end,
        pick = function(script)
            if pendingAsk() then return UI.Notice("Answer the agent's question first.") end
            local s = ns.Link.Send({ t = "script", e = selected.env, id = selected.id, sc = script.id })
            if s then awaiting[s] = { kind = "script", at = GetTime() } end
            UI.Notice(format('Asking the agent to run "%s"…', script.n))
        end,
    })
    menu:SetHeight(22)
    menu:SetPoint("TOPRIGHT", right, "TOPRIGHT", -18, -8)
    menu.label:SetFontObject(Skin.fonts.muted)
    menu:SetLabel("Scripts")
    menu:Hide()
    -- Hooked: the dropdown's hover highlight is on these already.
    menu:HookScript("OnEnter", function(self)
        Skin.Tooltip:SetOwner(self, "ANCHOR_BOTTOM")
        Skin.Tooltip:AddLine("Saved scripts")
        Skin.Tooltip:AddLine(unavailable() and "T3 keeps a machine's scripts in that machine's settings and doesn't share them with T3 WoW. Run them from T3." or "Picking one messages this thread's agent to run it. It takes a turn, with the thread's permissions, and a busy thread steers or queues as with any message. The result shows in the conversation, not in T3's terminal.")
        local blocked = blockedReason("script")
        if blocked then Skin.Tooltip:AddLine("|cffff8000" .. blocked .. "|r") end
        Skin.Tooltip:Show()
    end)
    menu:HookScript("OnLeave", function() Skin.Tooltip:Hide() end)

    -- Ask for the family only on opening the menu. A project can take several pages
    -- to read, and the player may have left the menu or the thread in the meantime.
    local request, source, family
    local agents = dropdown(right, "T3WoWAgentsMenu", 92, {
        alignRight = true,
        entries = function()
            local rows = {}
            local function add(thread, prefix)
                local title = thread.t ~= "" and thread.t or "Untitled"
                local label = prefix .. title .. "  " .. statusText(thread.s)
                rows[#rows + 1] = { text = label .. (thread.ro and " · Read-only" or ""), value = thread }
            end
            if family and family.parent then
                add(family.parent, "Parent · ")
            elseif inbox.view.parent then
                rows[1] = { text = "Parent thread", value = { id = inbox.view.parent, ro = true } }
            end
            if not family then
                rows[#rows + 1] = { text = "Loading subagents…", note = true }
            elseif not family.ok then
                rows[#rows + 1] = { text = family.x or "Couldn't load subagents", note = true }
            elseif #family.children == 0 then
                rows[#rows + 1] = { text = "No subagents", note = true }
            else
                rows[#rows + 1] = { text = "Subagents", note = true }
                for _, child in ipairs(family.children) do add(child, "") end
            end
            return rows
        end,
        isSelected = function() return false end,
        pick = function(thread)
            if selected == source then UI.OpenThread(thread.id, source.env, thread.ro) end
        end,
    })
    agents:SetHeight(22)
    agents.label:SetFontObject(Skin.fonts.muted)
    agents:SetLabel("Agents")
    agents:Hide()
    agents:SetScript("OnClick", function()
        source, family = selected, nil
        request = ns.Link.Send({ t = "agents", e = source.env, id = source.id })
        UI.OpenMenu(agents, agents.menu)
    end)

    function UI.TakeAgents(outcome)
        if request and request == outcome.s and source == selected and isSelectedView(inbox.view) then
            request, family = nil, outcome
            UI.RefreshMenu(agents)
        end
    end

    function UI.RenderHeaderMenus()
        local inset = (unavailable() or #openScripts() > 0) and WIDTH_SCRIPTS + 8 or 0
        menu:SetShown(inset > 0)
        menu:SetEnabled(not blockedReason("script"))
        if source ~= selected then UI.CloseMenu(agents) end
        local view = inbox and inbox.view
        local show = isSelectedView(view) and view.agents
        agents:SetShown(not not show)
        if show then
            agents:SetPoint("TOPRIGHT", right, "TOPRIGHT", -18 - inset, -8)
            inset = inset + 100
        end
        viewTitle:SetPoint("RIGHT", right, "RIGHT", -18 - inset, 0)
        PullRequests.titleInset = inset
    end
end

local approvalOpen = button(messageChild, "Open in T3", 120, function()
    if selected then openInT3(selected.id, selected.env) end
end)
approvalOpen:Hide()

local askSend = button(messageChild, "Submit answer", 112, function() UI.SendCurrent() end, "primary")
askSend:Hide()

-- The question (or the approval note) sits on a card, its content inset by SIZE.card.
local askCard = Skin.Box(messageChild, { shape = "panel", fill = "card", ring = "border", free = true, sub = -8 })
askCard:Hide()

local function askString(index)
    local fs = askStrings[index]
    if not fs then
        fs = messageChild:CreateFontString(nil, "OVERLAY")
        fs:SetFontObject(Skin.fonts.text)
        fs:SetJustifyH("LEFT")
        fs:SetWordWrap(true)
        fs:SetSpacing(2)
        askStrings[index] = fs
    end
    fs:SetNonSpaceWrap(false) -- a preview's string, handed out again for prose
    return fs
end

-- An option is a row, as in T3: a round mark for one pick (a square one where several may
-- be picked), its label with what it means under it, and its number at the right.
local function askButton(index)
    local b = askButtons[index]
    if not b then
        b = Skin.Button(CreateFrame("Button", nil, messageChild), "ghost")
        b:GetFontString():SetJustifyH("LEFT")
        b:GetFontString():SetWordWrap(false)
        b.mark = Skin.Box(b, { shape = "pill", fill = "off", ring = "border", height = 12, free = true, layer = "ARTWORK" })
        b.mark.proxy:SetSize(12, 12)
        b.about = b:CreateFontString(nil, "OVERLAY")
        b.about:SetFontObject(Skin.fonts.muted)
        b.about:SetJustifyH("LEFT")
        b.about:SetWordWrap(true)
        b.badge = Skin.Box(b, { shape = "control", fill = "raised", height = 18, free = true, layer = "ARTWORK" })
        b.badge:SetPoint("RIGHT", b, "RIGHT", -8, 0)
        b.badge.proxy:SetSize(20, 18)
        b.number = b:CreateFontString(nil, "OVERLAY")
        b.number:SetFontObject(Skin.fonts.small)
        b.number:SetPoint("CENTER", b.badge.proxy, "CENTER", 0, 0)
        b.dot = Skin.Box(b, { shape = "pill", fill = "accent", height = 6, free = true, layer = "ARTWORK", sub = 2 })
        b.dot:SetPoint("CENTER", b.mark.proxy, "CENTER")
        b.dot.proxy:SetSize(6, 6)
        b.tick = Skin.Glyph(b, "check", 14, "accent", "OVERLAY")
        b.tick:SetPoint("CENTER", b.mark.proxy, "CENTER", 1, 1)
        b:SetScript("OnClick", function(self)
            local picks = askState.picks[self.qi] or {}
            if self.multi then
                picks[self.oi] = not picks[self.oi]
            else
                picks = { [self.oi] = true }
            end
            askState.picks[self.qi] = picks
            renderView()
        end)
        askButtons[index] = b
    end
    return b
end

local function hideAsk()
    for _, fs in ipairs(askStrings) do fs:Hide() end
    for _, b in ipairs(askButtons) do b:Hide() end
    askSend:Hide()
    approvalOpen:Hide()
    askCard:Hide()
end

-- The card spans the conversation's width, from the top of `first` to the bottom of `last`
-- (both placed SIZE.card in from its left).
local function showCard(first, last)
    local inner = messageWidth() - 8 - 2 * SIZE.card
    askCard:ClearAllPoints()
    askCard:SetPoint("TOPLEFT", first, "TOPLEFT", -SIZE.card, SIZE.card)
    askCard:SetPoint("BOTTOMRIGHT", last, "BOTTOMLEFT", inner + SIZE.card, -SIZE.card)
    askCard:Show()
end

-- Draws the question (or the approval note) below what is laid out so far.
local function renderAsk(view)
    hideAsk()
    local ask = view.ask
    if setPlaceholder then setPlaceholder() end
    local x, width = 4 + SIZE.card, messageWidth() - 8 - 2 * SIZE.card
    local warn = Skin.Hex("warn")
    if not ask then
        if view.approval then
            local fs = askString(1)
            fs:SetFontObject(Skin.fonts.text)
            fs:SetWidth(width)
            fs:SetText("|cff" .. warn .. "Waiting for your approval.|r Approve or deny it in T3: by design, T3 doesn't take approvals from anywhere else. Open in T3 brings it up on this thread; Stop cancels the run from here.")
            flow.gap = flow.gap + SIZE.card
            place(fs, x, 10)
            place(approvalOpen, x, 18 + SIZE.card)
            showCard(fs, approvalOpen)
        elseif view.card then
            -- The game never takes the answer: what goes between it and the companion sits
            -- in files on disk, so a secret typed here would land there in plain text.
            local fs = askString(1)
            fs:SetFontObject(Skin.fonts.text)
            fs:SetWidth(width)
            local label = (view.card.l and view.card.l ~= "") and view.card.l or nil
            local asks = view.card.k == "link" and ("T3 asks you to link " .. (label or "a machine") .. ".")
                or ("T3 asks you for a secret" .. (label and (": " .. label) or "") .. ".")
            fs:SetText("|cff" .. warn .. asks .. "|r Answer it in T3: the game never takes it, so don't type it in the message box. Open in T3 brings it up on this thread; Stop cancels the run from here.")
            flow.gap = flow.gap + SIZE.card
            place(fs, x, 10)
            place(approvalOpen, x, 18 + SIZE.card)
            showCard(fs, approvalOpen)
        end
        return
    end
    if askState.k ~= ask.k then askState = { k = ask.k, picks = {} } end
    local si, bi = 0, 0
    local first, last
    flow.gap = flow.gap + SIZE.card
    local blocked = blockedReason("answer")
    for qi, q in ipairs(ask.qs or {}) do
        si = si + 1
        local head = askString(si)
        head:SetFontObject(Skin.fonts.muted)
        head:SetWidth(width)
        head:SetText(((q.h and q.h ~= "") and q.h or "Question") .. (q.m and " (pick any)" or ""))
        place(head, x, 8)
        first = first or head
        si = si + 1
        local question = askString(si)
        question:SetFontObject(Skin.fonts.strong)
        question:SetWidth(width)
        question:SetText(q.q or "")
        place(question, x, 8)
        last = question
        for oi, o in ipairs(q.o or {}) do
            bi = bi + 1
            local b = askButton(bi)
            b.qi, b.oi, b.multi = qi, oi, q.m
            local picked = askState.picks[qi] and askState.picks[qi][oi] and true or false
            local about = type(o.d) == "string" and o.d ~= "" and o.d ~= o.l and o.d or nil
            local label = b:GetFontString()
            b:SetText(o.l)
            b:SetWidth(width)
            label:SetWidth(width - 62)
            label:ClearAllPoints()
            b.mark:ClearAllPoints()
            b.about:ClearAllPoints()
            if about then
                b.mark:SetPoint("TOPLEFT", b, "TOPLEFT", 6, -8)
                label:SetPoint("TOPLEFT", 24, -7)
                b.about:SetPoint("TOPLEFT", label, "BOTTOMLEFT", 0, -2)
                b.about:SetWidth(width - 62)
                b.about:SetText(about)
                b:SetHeight(25 + math.max(12, b.about:GetStringHeight() or 0))
            else
                b.mark:SetPoint("LEFT", b, "LEFT", 6, 0)
                label:SetPoint("LEFT", 24, 0)
                b.about:SetText("")
                b:SetHeight(30)
            end
            b.about:SetShown(about ~= nil)
            b.number:SetText(oi)
            Skin.SetVariant(b, picked and "picked" or "ghost")
            b.mark.shape = q.m and "control" or "pill"
            b.mark:SetColors("off", picked and "accent" or "border")
            b.dot:SetShown(picked and not q.m)
            b.tick:SetShown(picked and q.m and true or false)
            b:SetEnabled(not blocked)
            place(b, x, 2)
            last = b
            -- Its preview (a mockup, a snippet: the companion keeps it to a few lines) under
            -- it in the code font, in line with the label, always shown as in T3.
            if type(o.p) == "string" and o.p ~= "" then
                si = si + 1
                local preview = askString(si)
                preview:SetFontObject(Skin.fonts.mono)
                preview:SetNonSpaceWrap(true) -- a line wider than the card breaks, not cut
                preview:SetWidth(width - 32)
                preview:SetText(o.p)
                place(preview, x + 24, 6)
                last = preview
            end
        end
        flow.gap = flow.gap + 12
    end
    if not first then return end
    -- Submitting is in the message box, where Send is, as in T3.
    local sending = askState.sent == ask.k and GetTime() - (askState.sentAt or 0) < ANSWER_TIMEOUT
    askSend:SetText(sending and "Submitting…" or (#ask.qs > 1 and "Submit answers" or "Submit answer"))
    askSend:SetEnabled(not sending and not blocked)
    askSend:Show()
    if blocked then
        si = si + 1
        local hint = askString(si)
        hint:SetFontObject(Skin.fonts.small)
        hint:SetWidth(width)
        hint:SetText("|cffff8000" .. blocked .. " Answer it in T3.|r")
        place(hint, x, 18 + SIZE.card)
        showCard(first, hint)
    else
        flow.gap = 18 + SIZE.card
        showCard(first, last)
    end
end

-- The line T3 draws where a thread moved to another provider, its context was compacted or
-- a fresh session started: its text in the middle, a rule each side. A message that started
-- a fresh session (item.ns, from /clear) or moved provider (item.ho) gets it above itself; a
-- compaction (item.rule) is one in the list.
local Handoff = { pool = {}, used = 0 }

function Handoff.Release()
    for _, line in ipairs(Handoff.pool) do
        line.text:Hide()
        line.left:Hide()
        line.right:Hide()
    end
    Handoff.used = 0
end

function Handoff.Place(text)
    Handoff.used = Handoff.used + 1
    local line = Handoff.pool[Handoff.used]
    if not line then
        line = { text = messageChild:CreateFontString(nil, "OVERLAY"), left = Skin.Line(messageChild), right = Skin.Line(messageChild) }
        line.text:SetFontObject(Skin.fonts.muted)
        line.text:SetJustifyH("CENTER")
        line.text:SetWordWrap(false)
        -- The theme sizes its lines when it's applied, and that was before this one existed.
        line.left:SetHeight(Skin.px)
        line.right:SetHeight(Skin.px)
        Handoff.pool[Handoff.used] = line
    end
    line.text:SetWidth(messageWidth() - 8)
    line.text:SetText(text)
    place(line.text, 4, 18)
    local room = math.ceil((line.text:GetStringWidth() or 0) / 2) + 8
    line.left:ClearAllPoints()
    line.left:SetPoint("LEFT", line.text, "LEFT", 0, 0)
    line.left:SetPoint("RIGHT", line.text, "CENTER", -room, 0)
    line.left:Show()
    line.right:ClearAllPoints()
    line.right:SetPoint("LEFT", line.text, "CENTER", room, 0)
    line.right:SetPoint("RIGHT", line.text, "RIGHT", 0, 0)
    line.right:Show()
end

-- What the agent did between its messages, as T3 draws it: a dimmed line with a chevron,
-- collapsed until clicked. item.w = { p, l }: the row's first and last positions in the
-- thread (l names the row). What's in it is read when it's first opened and kept here, so
-- closing and opening it again costs nothing. view.det = { { l, b = segments, bad } }.
UI.Work = { open = {}, bodies = {}, asked = {}, retry = {} }
do
    local Work = UI.Work
    local ROW_GAP, GROUP_GAP = 10, 14
    local WORK_ICON = { b = "brain", c = "terminal", t = "hammer", q = "message", r = "eye", e = "pencil", s = "search", w = "globe" }

    -- How long since `since` (a time from the companion, on this computer's clock), as T3 says
    -- it: seconds show whenever minutes do ("12m 0s"), hours alone stay bare ("1h").
    local function elapsed(since)
        local seconds = math.max(0, time() - since)
        if seconds < 60 then return seconds .. "s" end
        local h, m, s = floor(seconds / 3600), floor(seconds % 3600 / 60), seconds % 60
        local parts = {}
        if h > 0 then parts[#parts + 1] = h .. "h" end
        if m > 0 then parts[#parts + 1] = m .. "m" end
        if s > 0 or m > 0 then parts[#parts + 1] = s .. "s" end
        return table.concat(parts, " ")
    end

    -- Every second: the running turn's clock. Kept here, so it spends no updates.
    function Work.Tick()
        if Work.live then Work.live:SetText("Working for " .. elapsed(Work.liveSince)) end
    end

    -- Takes in the contents that have arrived. Another thread starts over.
    function Work.Take(view)
        if Work.thread ~= view.id then
            Work.thread, Work.open, Work.bodies, Work.asked, Work.retry = view.id, {}, {}, {}, {}
        end
        for _, d in ipairs(type(view.det) == "table" and view.det or {}) do
            if type(d) == "table" and type(d.b) == "table" and (Work.asked[d.l] or Work.retry[d.l]) then
                Work.bodies[d.l], Work.asked[d.l], Work.retry[d.l] = d.b, nil, d.bad == 1 or nil
            end
        end
    end

    function Work.Toggle(w)
        local opening = not Work.open[w.l]
        Work.open[w.l] = opening or nil
        if opening and not w.fold and (Work.retry[w.l] or not Work.bodies[w.l]) and not Work.asked[w.l] then
            Work.bodies[w.l], Work.retry[w.l], Work.asked[w.l] = nil, nil, true
            ns.Link.Send({ t = "detail", e = selected.env, id = selected.id, p = w.p, l = w.l })
        end
        renderView()
    end

    function Work.Place(fs, w, text)
        if not rawget(fs, "chevron") then
            fs.chevron = Skin.Glyph(messageChild, "chevron", 12, "dim", "OVERLAY")
            fs.workText = messageChild:CreateFontString(nil, "OVERLAY")
            fs.workText:SetFontObject(Skin.fonts.muted)
            fs.workText:SetJustifyH("LEFT")
            fs.workText:SetWordWrap(false)
            fs.workIcon = Skin.Glyph(messageChild, "message", 14, "muted", "OVERLAY")
            fs.workAnswer = messageChild:CreateFontString(nil, "OVERLAY")
            fs.workAnswer:SetFontObject(Skin.fonts.strong)
            fs.workAnswer:SetJustifyH("LEFT")
            fs.workAnswer:SetWordWrap(false)
            fs.workTime = messageChild:CreateFontString(nil, "OVERLAY")
            fs.workTime:SetFontObject(Skin.fonts.small)
            fs.workTime:SetWordWrap(false)
        end
        fs.bubble:Hide()
        local open = Work.open[w.l] == true
        local width = messageWidth() - 8
        Skin.PointGlyph(fs.chevron, not open)
        -- Rows sit close together, and a group as far from the message above as from the one
        -- below. A message leaves 18 under it (more around a bubble or a code box: kept).
        if flow.last then flow.gap = flow.rowLast == flow.last and ROW_GAP or flow.gap - (18 - GROUP_GAP) end
        -- The turn still going, which opens nothing and tells its own time.
        if w.live then
            fs.workText:SetWidth(width)
            fs.workText:SetText("Working for " .. elapsed(w.live))
            place(fs.workText, 4, GROUP_GAP)
            flow.rowLast = fs.workText
            Work.live, Work.liveSince = fs.workText, w.live
            anchorMessage(fs, fs.workText, 0, fs.workText, 0, width)
            return
        end
        -- "Worked for": its text, with the chevron right after it. What it folds is drawn
        -- (or not) as the conversation's own items.
        if w.fold then
            fs.workText:SetWidth(width - 18)
            fs.workText:SetText(text)
            local textWidth = math.min(width - 18, math.ceil(fs.workText:GetStringWidth() or 0) + 1)
            fs.workText:SetWidth(textWidth)
            place(fs.workText, 4, GROUP_GAP)
            flow.rowLast = fs.workText
            fs.chevron:ClearAllPoints()
            fs.chevron:SetPoint("LEFT", fs.workText, "RIGHT", 6, 0)
            fs.chevron:Show()
            anchorMessage(fs, fs.workText, 0, fs.workText, 0, textWidth + 18)
            return
        end
        -- An icon for what it was on the left, the chevron at the right edge. A question
        -- also says what you answered and when.
        local q = type(w.q) == "table" and w.q or nil
        local first = fs.workIcon
        first:SetTexture("Interface\\AddOns\\T3WoW\\Media\\" .. (q and "message" or WORK_ICON[w.k] or "hammer"))
        place(first, 4, open and ROW_GAP or GROUP_GAP)
        flow.rowLast = first
        -- The game finds a new file only when it starts: one started before this version
        -- draws no icon rather than a square. Faded, not hidden: the row hangs from it.
        local file = not first.GetTextureFilePath or first:GetTextureFilePath()
        first:SetAlpha((file ~= nil and file ~= "") and 1 or 0)
        fs.chevron:ClearAllPoints()
        fs.chevron:SetPoint("LEFT", first, "LEFT", width - 12, 0)
        -- A question still waiting opens nothing: its card is further down.
        fs.chevron:SetShown(not w.still)
        local textX, textWidth = 20, width - 40
        if q then
            fs.workTime:SetText(type(q.at) == "number" and q.at > 0 and type(date) == "function" and date("%H:%M", q.at) or "")
            local timeWidth = math.ceil(fs.workTime:GetStringWidth() or 0) + 1
            fs.workTime:SetWidth(timeWidth)
            fs.workTime:ClearAllPoints()
            fs.workTime:SetPoint("LEFT", first, "LEFT", width - 20 - timeWidth, 0)
            fs.workTime:Show()
            local answerWidth = 0
            local answer = type(q.a) == "string" and q.a or ""
            if answer ~= "" then
                local most = floor(width * 0.3)
                fs.workAnswer:SetWidth(most)
                fs.workAnswer:SetText(answer)
                answerWidth = math.min(most, math.ceil(fs.workAnswer:GetStringWidth() or 0) + 1)
                fs.workAnswer:SetWidth(answerWidth)
            end
            textWidth = width - 20 - 20 - timeWidth - 10 - (answerWidth > 0 and answerWidth + 10 or 0)
            if answerWidth > 0 then
                fs.workAnswer:ClearAllPoints()
                fs.workAnswer:SetPoint("LEFT", first, "LEFT", textX + textWidth + 10, 0)
                fs.workAnswer:Show()
            end
        end
        fs.workText:ClearAllPoints()
        fs.workText:SetPoint("LEFT", first, "LEFT", textX, 0)
        fs.workText:SetWidth(math.max(20, textWidth))
        fs.workText:SetText(text)
        fs.workText:Show()
        anchorMessage(fs, first, 0, first, 0, width)
        if not open then return end
        local color, shown = "|cff" .. Skin.Hex("muted"), {}
        for i, seg in ipairs(Work.bodies[w.l] or { "Loading…" }) do
            shown[i] = type(seg) == "string" and (color .. seg .. "|r") or seg
        end
        Mono.Place(shown, false)
        flow.gap = flow.gap - (18 - GROUP_GAP)
    end

    -- A notice T3 put in the thread (item.nt): a row of its own, as T3 draws it, its alert icon
    -- and its words in the warning color, whole. T3 puts a Sign in button on a server that
    -- needs one (item.si), which the game can't offer: it says where to sign in instead.
    function Work.Notice(fs, text, signIn)
        if not rawget(fs, "noticeIcon") then
            fs.noticeIcon = Skin.Glyph(messageChild, "alert", 14, "warn", "OVERLAY")
        end
        fs.bubble:Hide()
        fs:SetFontObject(Skin.fonts.text)
        fs:SetWidth(messageWidth() - 8 - 20)
        local hint = signIn and (" |cff" .. Skin.Hex("muted") .. "Sign in from T3 Code: the game can't.|r") or ""
        fs:SetText("|cff" .. Skin.Hex("warn") .. text .. "|r" .. hint)
        if flow.last then flow.gap = flow.rowLast == flow.last and ROW_GAP or flow.gap - (18 - GROUP_GAP) end
        place(fs, 24, GROUP_GAP)
        flow.rowLast = fs
        local icon = fs.noticeIcon
        icon:ClearAllPoints()
        icon:SetPoint("TOPRIGHT", fs, "TOPLEFT", -6, 0)
        -- The game finds a new file only when it starts: one started before this version
        -- draws no icon rather than a square.
        local file = not icon.GetTextureFilePath or icon:GetTextureFilePath()
        icon:SetAlpha((file ~= nil and file ~= "") and 1 or 0)
        icon:Show()
    end
end

-- What the conversation was last drawn from. An update that left out the open thread and
-- the list keeps the same tables (see keepParts in Link.lua), and then the conversation
-- stays as drawn: drawing a long one again costs the game about 20 ms.
local drawn = {}
local function drawnAsIs()
    local kept = {}
    for _, part in ipairs(inbox and type(inbox.same) == "table" and inbox.same or {}) do kept[part] = true end
    return kept.view and kept.threads and drawn.view ~= nil and drawn.view == inbox.view and drawn.listed == selectedThread()
        and drawn.selected == selected and drawn.echo == echo and drawn.sent == askState.sent and drawn.trust == inbox.trust and drawn.uns == inbox.uns
end

-- Going to a quote's source (see UI.Quote): quote Quote.id, in the thread Quote.where names,
-- has its words marked until Quote.untilT, in the item its segment names in the view now
-- (Quote.item, worked out on every draw: items move as messages come in); the view scrolls
-- to them until Quote.scrollUntil. A source not loaded yet is waited for in Quote.pending.
do
    local Quote = UI.Quote
    local WAIT = 30 -- for a page of earlier messages, at most

    local function here() return selected and (tostring(selected.env) .. ":" .. tostring(selected.id)) end
    local LOADING = "Loading earlier messages to find the quoted one…"
    -- Lays out the text before the quoted words, unseen (see Quote.Target): on a frame drawn
    -- at no alpha, since a font object brings its text color back, alpha and all.
    local probeHost = CreateFrame("Frame", nil, messageChild)
    probeHost:SetAlpha(0)
    probeHost:SetSize(1, 1)
    probeHost:SetPoint("TOPLEFT")
    local probe = probeHost:CreateFontString(nil, "OVERLAY")
    -- A font from the start: the game refuses SetText on a string with none, and Clear
    -- empties it on every thread opened, before any quote was looked for.
    probe:SetFontObject(Skin.fonts.text)
    probe:SetWordWrap(true)
    probe:SetSpacing(2)
    probe:SetPoint("TOPLEFT")

    -- What became of a click, over the box for a while: on the next frame, never in a draw.
    local function say(text) Quote.said = text end

    function Quote.Clear()
        Quote.id, Quote.item, Quote.target, Quote.pending, Quote.next, Quote.said = nil, nil, nil, nil, nil, nil
        probe:SetText("")
        if notice == LOADING then notice, UI.noticeKept = nil, nil end
    end

    -- The quote `id` in the view, and the place of the message it's in.
    local function find(view, id)
        for n, item in ipairs(type(view) == "table" and type(view.items) == "table" and view.items or {}) do
            for _, g in ipairs(type(item.g) == "table" and item.g or {}) do
                if type(g) == "table" and g.id == id then return g, n end
            end
        end
    end

    -- Before a draw: where the source being shown is in this view, if it's still in it.
    function Quote.Resolve(view)
        -- Set again when the source is drawn: a region not drawn now may be another's.
        Quote.item, Quote.target = nil, nil
        if not Quote.id then return end
        local seg = Quote.where == here() and find(view, Quote.id)
        if seg and seg.i then Quote.item = seg.i else Quote.id, Quote.target = nil, nil end
    end

    -- Whether item i of the open thread is the source being shown.
    function Quote.On(i) return Quote.id ~= nil and Quote.item == i end

    function Quote.MarksFor(i, item)
        if Quote.On(i) then return Quote.Ranges(item, Quote.id) end
    end

    -- What the view scrolls to: the piece with the first quoted words, and how far down it
    -- they start (a share of its text: the game can't say where a word is drawn), else the
    -- message's top.
    function Quote.Target(fs, marks, item)
        local first
        for piece in pairs(marks or {}) do
            if not first or piece < first then first = piece end
        end
        local region, text, key = nil, nil, first
        if first == 0 and not fs:IsShown() then first = 1 end -- drawn as a segment (a PR it names)
        if first == 0 then
            region, text = fs, item.x
        elseif first then
            local seg = type(item.g) == "table" and item.g[first]
            region, text = Mono.placed and Mono.placed[first], type(seg) == "table" and seg.c or (type(seg) == "string" and seg) or item.x
        end
        Quote.frac, Quote.measured, Quote.offset = 0, false, nil
        -- Laid out run by run: the row the marked words start on is known.
        if region and type(rawget(region, "cited")) == "number" then Quote.offset = rawget(region, "cited") end
        if region and type(text) == "string" and #text > 0 then
            local from = marks[key][1][1]
            Quote.frac = (from - 1) / #text
            -- A string of its own: the text before the words, laid out as it is, says how far
            -- down they are (read in the driver, once it's laid out).
            if region.GetObjectType and region:GetObjectType() == "FontString" then
                local before = text:sub(1, from - 1)
                local code = region ~= fs and type(item.g) == "table" and type(item.g[first]) == "table"
                if code then before = before:gsub("|", "||") end
                -- Colors take no room, and none may show.
                before = before:gsub("||", "\0"):gsub("|c%x%x%x%x%x%x%x%x", ""):gsub("|r", ""):gsub("%z", "||")
                probe:SetFontObject(region:GetFontObject())
                probe:SetTextColor(0, 0, 0, 0)
                probe:SetShadowColor(0, 0, 0, 0)
                probe:SetNonSpaceWrap(code)
                probe:SetWidth(region:GetWidth())
                probe:SetText(before .. "x")
                Quote.measured = true
            end
        end
        Quote.target = region or fs.hit
    end

    function Quote.Reveal(id)
        local view = inbox and inbox.view
        local seg = selected and isSelectedView(view) and find(view, id)
        local item = seg and seg.i and view.items[seg.i]
        if type(item) ~= "table" then return end
        local now = GetTime()
        Quote.id, Quote.where, Quote.item, Quote.target = id, here(), seg.i, nil
        Quote.untilT, Quote.scrollUntil = now + Quote.HOLD, now + 0.5
        scrollToEnd = false
        -- Found: the line saying it was being looked for goes.
        if notice == LOADING then notice, UI.noticeKept = nil, nil end
        -- Inside a finished turn's row that's closed: the row opens.
        if type(item.f) == "string" then UI.Work.open[item.f] = true end
        renderView()
    end

    function Quote.Go(seg)
        if type(seg) ~= "table" or not selected then return end
        -- Clicked again while it's looked for: it still is.
        if seg.ea and Quote.pending and Quote.pending.id == seg.id and Quote.pending.where == here() then return end
        Quote.pending, Quote.next = nil, nil
        if seg.file then return openInT3(selected.id, selected.env) end
        if seg.i then return Quote.Reveal(seg.id) end
        if seg.ea then
            local _, index = find(inbox and inbox.view, seg.id)
            Quote.pending = { id = seg.id, where = here(), index = index or 0, tries = 1, at = GetTime() }
            ns.Link.Send({ t = "more" })
            return say(LOADING)
        end
        if seg.far then return say("The quoted message is further back than the game can show.") end
        if seg.th then
            if envById(seg.e) then return UI.OpenThread(seg.th, seg.e) end
            return say("The quote is from a thread on a machine T3 WoW doesn't see.")
        end
        say("The quoted message is no longer in this thread.")
    end

    -- A view has come while a quote's source was being loaded: there it is, or more is
    -- loaded (when the last page brought earlier messages: the quote's own message moved
    -- down), up to a point.
    function Quote.Resume(view)
        local p = Quote.pending
        if not p then return end
        if p.where ~= here() then
            Quote.pending = nil
            if notice == LOADING then notice, UI.noticeKept = nil, nil end
            return
        end
        local seg, index = find(view, p.id)
        if not seg then
            Quote.pending = nil
        elseif seg.i then
            -- Shown on the next frame, not inside the drawing of this one.
            Quote.pending, Quote.next = nil, { id = seg.id, where = p.where }
        elseif seg.ea and index > p.index and p.tries < 8 then
            p.index, p.tries, p.at = index, p.tries + 1, GetTime()
            ns.Link.Send({ t = "more" })
        elseif seg.far or (seg.ea and index > p.index) then
            Quote.pending = nil
            say("The quoted message is further back than the game can show.")
        elseif not seg.ea then
            Quote.pending = nil
            say("The quoted message is no longer in this thread.")
        end
    end

    local driver = CreateFrame("Frame", nil, messageScroll)
    driver:SetScript("OnUpdate", function()
        local now = GetTime()
        if Quote.said then
            -- Loading stays said for as long as it's waited for.
            notice, UI.noticeKept = Quote.said, now + (Quote.said == LOADING and WAIT or 10)
            Quote.said = nil
            UI.Refresh(true)
        end
        if Quote.measured and now >= Quote.scrollUntil then
            Quote.measured = false
            probe:SetText("")
        end
        if Quote.pending and now - Quote.pending.at > WAIT then
            Quote.pending = nil
            notice, UI.noticeKept = "The quoted message is further back than the game can show.", now + 10
            UI.Refresh(true)
        end
        if Quote.next then
            local next = Quote.next
            Quote.next = nil
            if next.where == here() then Quote.Reveal(next.id) end
        end
        if not Quote.id then return end
        if Quote.where ~= here() then
            Quote.Clear()
            return
        end
        -- Text is laid out a frame or two after it's set: the place is worked out again
        -- until it settles. The words sit a little below the top, as in T3.
        local top, at = messageChild:GetTop(), Quote.target and Quote.target:GetTop()
        if now < Quote.scrollUntil and top and at then
            local tall = Quote.measured and probe:GetStringHeight() or 0
            if Quote.offset then
                at = at - Quote.offset
            elseif tall > 0 then
                -- Down to the line the words start on (the probe holds that line too).
                local _, size = probe:GetFont()
                at = at - math.max(0, tall - (tonumber(size) or 14) - 2)
            else
                at = at - (Quote.frac or 0) * (Quote.target:GetHeight() or 0)
            end
            local room = messageScroll:GetHeight() or 0
            messageScroll:SetVerticalScroll(math.max(0, math.min(scrollRange(), top - at - math.min(120, room / 3))))
        end
        if now >= Quote.untilT then
            Quote.id, Quote.target = nil, nil
            renderView()
        end
    end)
    -- Scrolling yourself takes over from the jump.
    messageScroll:HookScript("OnMouseWheel", function() Quote.scrollUntil = 0 end)
end

function renderView()
    drawn = {}
    -- The conversation is hidden while the window is resized, and drawn when you let go.
    if Sizing.from then return end
    -- Stay at the end while new messages come in, unless you scrolled up to read.
    local stickToBottom = scrollToEnd
        or messageScroll:GetVerticalScroll() >= scrollRange() - 8
    for _, fs in pairs(messageStrings) do
        fs:Hide()
        fs.hit:Hide()
        fs.bubble:Hide()
        if rawget(fs, "card") then
            fs.card:Hide()
            fs.head:Hide()
            fs.state:Hide()
        end
        Changes.Hide(fs)
        if rawget(fs, "lostBox") then
            fs.lostBox:Hide()
            fs.lostIcon:Hide()
        end
        if rawget(fs, "audioBox") then
            fs.audioBox:Hide()
            fs.audioIcon:Hide()
            fs:SetWordWrap(true)
        end
        if rawget(fs, "noticeIcon") then fs.noticeIcon:Hide() end
        if rawget(fs, "chevron") then
            fs.chevron:Hide()
            fs.workText:Hide()
            fs.workIcon:Hide()
            fs.workAnswer:Hide()
            fs.workTime:Hide()
        end
    end
    UI.Work.live = nil
    PullRequests.SetInView(nil)
    Mono.Release()
    UI.Copy.Release()
    Pictures.Release()
    Handoff.Release()
    hideAsk()
    earlier:Hide()
    UI.RenderHeaderMenus()
    if selected and selected.new then
        messageScroll:Hide()
        newPanel:Show()
        local project = selectedProject()
        viewTitle:SetText("New thread")
        setViewMeta("")
        -- Only what the layout can't say: it's turned off, or the picks wouldn't be heard.
        local blocked = blockedReason("new")
        newHelp:SetText(blocked and ("|cffff8000" .. blocked .. "|r")
            or (inbox and inbox.sel and "")
            or "The thread uses the project's default model and mode.")
        projectMenu:SetLabel(project and project.t
            or (selected.project and "|cffff4040gone: pick another|r" or "No project"))
        workspaceMenu:SetShown(selected.project ~= nil)
        workspaceMenu:SetLabel(WORKSPACE_NAME[UI.InWorktree() and "worktree" or "checkout"])
        return
    end
    newPanel:Hide()
    messageScroll:Show()
    if not selected then
        viewTitle:SetText("Pick a thread")
        setViewMeta("")
        flowStart(0)
        fit(true)
        return
    end
    local view = inbox and inbox.view
    if not isSelectedView(view) then view = nil end
    local listed = selectedThread()
    viewTitle:SetText((view and view.t) or (listed and listed.t) or "")
    local status = (listed and listed.s) or (view and view.s)
    local e = envById(selected.env)
    local meta = format("%s · %s", e and e.name or "?", age(listed and (listed.la or listed.at)))
    if view and view.parent then
        meta = format("%s · %s · %s", view.ro and "Read-only subagent" or "Subagent", statusText(status), e and e.name or "?")
    end
    -- The branch its checkout is on, last so a long one is what gets cut short. Only the
    -- open thread's read carries it (T3's list doesn't), so the list rows go without.
    if view and view.br and view.br ~= "" then
        meta = meta .. " · " .. view.br
    end
    local moved = (view and view.mv) or (listed and listed.mv)
    if moved then meta = format("Continues on %s · %s", moved, meta) end
    setViewMeta(meta, view and view.prs)
    if not view then
        flowStart(0)
        placeMessage(messageString(1), "|cff" .. Skin.Hex("dim") .. "Loading…|r", false)
        fit(true)
        return
    end
    UI.Work.Take(view)
    UI.Quote.Resolve(view)
    PullRequests.SetInView(view.prs)
    flowStart(0)
    if view.more then
        earlier:SetPoint("TOP", messageChild, "TOP", 0, 0)
        earlier:Show()
        flowStart(30)
    end
    local items = view.items or {}
    local count = #items
    -- Its row says the turn is going, in place of the line at the end.
    local liveRow = false
    for i, item in ipairs(items) do
        liveRow = liveRow or (type(item.w) == "table" and item.w.live ~= nil)
        -- Inside a finished turn's "Worked for" row (f names it), while that is closed.
        if type(item.f) ~= "string" or UI.Work.open[item.f] then
            local fs = messageString(i)
            if item.ns == 1 then Handoff.Place("New session") end
            if item.ho then Handoff.Place("Context handoff · " .. item.ho) end
            local rule = item.rule == 1
            local work = type(item.w) == "table" and item.w or false
            local notice = not work and item.nt == 1
            local card = type(item.d) == "table"
            local changes = not card and type(item.cf) == "table" and item.cf
            local lost = not card and item.lost == 1
            local picture = not card and item.im ~= nil and Pictures.Place(fs, item.im, item.r == "u")
            -- A video (its picture, or the line in its place) or audio the companion plays.
            local play = not card and type(item.pl) == "table" and type(item.pl.k) == "string" and item.pl
            local audio = play and not play.v and item.im == nil
            if work then
                UI.Work.Place(fs, work, item.x)
            elseif notice then
                UI.Work.Notice(fs, item.x, item.si == 1)
            elseif rule then
                Handoff.Place(item.x)
            elseif card then
                placeCard(fs, item.d)
            elseif changes then
                placeChanges(fs, changes)
            elseif lost then
                Pictures.Lost(fs, item.r == "u", play and play.v)
            elseif audio then
                Pictures.Audio(fs, play, item.r == "u")
            elseif not picture then
                local marks = UI.Quote.MarksFor(i, item)
                placeMessage(fs, item.x, item.r == "u", item.g, marks)
                if UI.Quote.On(i) then UI.Quote.Target(fs, marks, item) end
            end
            -- A message, and a turn's changed files, can be copied: by the companion, or in the
            -- copy box, which takes the message's text, not its segments (the code with its
            -- markdown). cx is that text with each model T3 names written as model:..., where
            -- the view shows its name. Emoji are as the view draws them: the box's font can't
            -- draw them either.
            -- A companion that copies says where each message is (p): a line with none is
            -- a picture's placeholder, not a message.
            local copyable = not work and not notice and not rule and not card and not lost and not picture and not play
                and (type(item.p) == "number" or not (inbox and inbox.cp))
            fs.hit.copyText = copyable and (item.cx or item.x) or false
            fs.copyIcon = false
            if copyable then UI.Copy.ForItem(fs, item, not changes and Mono.codes or nil) end
            -- A picture enlarges instead.
            fs.hit.picture = picture and item.im or false
            -- A video or audio plays instead.
            fs.hit.play = play or false
            -- A row opens instead.
            fs.hit.work = work
            -- A picture that couldn't be loaded has nothing to enlarge or copy; a delegated
            -- task's card isn't a message to copy.
            fs.hit:SetShown((play or not lost) and not rule and not notice and not card and not (work and work.still))
            -- A quote's source, while it's shown, has the hover tint.
            if UI.Quote.On(i) then fs.hover:Show() end
        end
    end
    if echo and echo.id == selected.id then
        -- Your message is in once any recent message of yours matches it: the agent may
        -- already have answered, so it needn't be the last one. Compare letters and digits
        -- only, since the thread view reformats text (markdown, escaped pipes). A message that
        -- names a model shows its name; its copy text (cx) has the model:... that went out.
        local function key(text)
            return (text or ""):gsub("||", ""):gsub("|c%x%x%x%x%x%x%x%x", ""):gsub("|r", ""):gsub("[^%w]", ""):lower():sub(1, 40)
        end
        -- The view also drops what it can't show (a code fence's language, a link's address),
        -- so the companion says outright which of the game's sends it shows (view.sent, by
        -- command number, from the message id T3's send answered with).
        local wanted, sent, arrived = key(echo.text), key(echo.sent), false
        -- Only this UI session's: a crash rolls command numbers back, so an earlier one's mean
        -- other sends.
        for _, s in ipairs((type(view.sent) == "table" and ns.Link.IsCurrent(inbox)) and view.sent or {}) do
            if s == echo.s then arrived = true break end
        end
        if not arrived then
            for i = count, math.max(1, count - 7), -1 do
                local item = items[i]
                if item.r == "u" and (key(item.x) == wanted or (item.cx and (key(item.cx) == wanted or key(item.cx) == sent))) then arrived = true break end
            end
        end
        if arrived then
            echo = nil
        else
            if echo.fresh then Handoff.Place("New session") end
            local fs = messageString(count + 1)
            local pictures = (echo.images or 0) > 0 and format("[%d %s]\n", echo.images, echo.images == 1 and "image" or "images") or ""
            placeMessage(fs, "|cff" .. Skin.Hex("dim") .. "(sending)|r\n" .. pictures .. echo.text:gsub("|", "||"), true)
        end
    end
    renderAsk(view)
    if WORKING[status] and not liveRow then
        placeMessage(messageString(count + 2), "|cff" .. Skin.Hex("muted") .. "Working…|r", false)
    end
    -- Sized now from what the game has laid out; `settle` sizes it again as text heights
    -- settle.
    if stickToBottom then scrollToEnd = false end
    fit(stickToBottom)
    UI.Quote.Resume(view)
    drawn = { view = view, listed = listed, selected = selected, echo = echo, sent = askState.sent, trust = inbox.trust, uns = inbox.uns }
end

-- ---------------------------------------------------------------- composer

-- The box is a card; its outline takes the focus color while you type.
local inputScroll = CreateFrame("ScrollFrame", nil, right, "UIPanelScrollFrameTemplate")
-- It leaves room inside the card, under the text, for the model, effort and Send or Stop.
-- In New Thread the card moves to the middle (Selectors.PlaceBox).
inputScroll:SetPoint("BOTTOMLEFT", 28, 48)
inputScroll:SetPoint("BOTTOMRIGHT", -40, 48)
inputScroll:SetHeight(60)
Skin.ScrollBar(inputScroll)
local inputBg = CreateFrame("Frame", nil, right)
inputBg:SetPoint("TOPLEFT", inputScroll, -10, 10)
inputBg:SetPoint("BOTTOMRIGHT", inputScroll, 26, -36)
inputBg:SetFrameLevel(math.max(0, inputScroll:GetFrameLevel() - 1))
local inputBox = Skin.Box(inputBg, { shape = "panel", fill = "input", ring = "border" })

-- The list that opens as you type / $ or @ (filled in further down, once what it reads exists).
-- On UI, not a local of its own: the file has all of Lua's 200 locals in one chunk.
UI.Picker = {}

local input = CreateFrame("EditBox", nil, inputScroll)
input:SetMultiLine(true)
input:SetAutoFocus(false)
input:SetFontObject(Skin.fonts.text)
input:SetTextInsets(0, 0, 2, 2)
input:SetWidth(messageWidth() - 24)
input:SetScript("OnEditFocusGained", function()
    inputBox:SetColors(nil, "focus")
end)
input:SetScript("OnEditFocusLost", function()
    inputBox:SetColors(nil, "border")
    -- Not at once: a click on one of the picker's rows may be what took the focus.
    C_Timer.After(0.2, function()
        if not input:HasFocus() then UI.Picker.Close() end
    end)
end)
input:SetMaxBytes(16000)
inputScroll:SetScrollChild(input)
input:SetScript("OnEscapePressed", function(self)
    if not UI.Picker.Close() then self:ClearFocus() end
end)
inputScroll:SetScript("OnMouseDown", function() input:SetFocus() end)
local placeholder = input:CreateFontString(nil, "OVERLAY")
placeholder:SetFontObject(Skin.fonts.small)
placeholder:SetPoint("TOPLEFT", 0, -3)
placeholder:SetText("Message the agent (Shift+Enter for a new line)")
input:SetScript("OnTextChanged", function(self, userInput)
    placeholder:SetShown(self:GetText() == "")
    UI.Picker.Update(userInput)
    UI.ComposerButton()
end)
-- What the empty box says: what Enter does, or that the companion's setting turned it off.
setPlaceholder = function()
    local asking = pendingAsk() ~= nil
    local blocked = blockedReason((selected and selected.new) and "new" or (asking and "answer" or "send"))
    local view = inbox and inbox.view
    local card = not asking and isSelectedView(view) and view.card
    placeholder:SetText(blocked or (asking and "Type your own answer, or a note to go with your pick")
        or (card and "Answer T3's card in T3, not here (a message goes to the agent)")
        or (inbox and inbox.pi and ((IsMacClient and IsMacClient()) and "Message the agent (Shift+Enter for a new line, Cmd+V pastes images too)"
            or "Message the agent (Shift+Enter for a new line, Ctrl+V pastes images too)"))
        or "Message the agent (Shift+Enter for a new line)")
end
input:SetScript("OnCursorChanged", function(_, _, y, _, height)
    local offset = inputScroll:GetVerticalScroll()
    if -y < offset then inputScroll:SetVerticalScroll(-y)
    elseif -y + height > offset + inputScroll:GetHeight() then inputScroll:SetVerticalScroll(-y + height - inputScroll:GetHeight()) end
end)

-- ---------------------------------------------------------------- pasting images
-- The game can't read the clipboard, and Ctrl+V (Cmd+V on a Mac) pastes only text into the box. When it
-- pastes nothing, the clipboard may hold an image: the companion reads it, and keeps it
-- for the message being written (a thread's, or New Thread's), drawn small above the box
-- (inbox.att: { d = the message, i = its number, w, h, f, tw, th for the small picture's
-- image slot and size, bf, bw, bh for the large one's }). It takes the paste only right
-- after a real Ctrl+V in WoW, so no other addon can paste for you. A click enlarges one,
-- each × takes one back, and Send sends them along.
-- One table, not a local each: the file is near Lua's 200 locals in one chunk.
local Paste = {}
do
    local MAX_PASTED = 8
    local PASTE_HEIGHT = 44
    Paste.rowHeight = PASTE_HEIGHT + 6

    -- The message being written: "new" in New Thread, else "<machine>:<thread>".
    function Paste.DraftKey()
        if not selected then return nil end
        if selected.new then return "new" end
        return (selected.env or "") .. ":" .. tostring(selected.id)
    end

    function Paste.For(key)
        local list = {}
        for _, image in ipairs(key and inbox and type(inbox.att) == "table" and inbox.att or {}) do
            if type(image) == "table" and image.d == key then list[#list + 1] = image end
        end
        return list
    end

    local function requestPaste()
        local key = Paste.DraftKey()
        -- An older companion can't paste: Ctrl+V just pastes text, as it always did.
        if not key or not (inbox and inbox.pi) then return end
        local blocked = blockedReason("paste")
        if blocked then return UI.Notice(blocked) end
        if #Paste.For(key) >= MAX_PASTED then return UI.Notice(format("A message takes %d images at most.", MAX_PASTED)) end
        local s = ns.Link.Send({ t = "paste", d = key })
        if s then awaiting[s] = { kind = "paste", at = GetTime() } end
        UI.Refresh()
    end

    -- Held, V repeats: one paste per press. The next once V is let go, or (should the game not
    -- say so) after a moment with no repeat.
    local lastV
    input:HookScript("OnKeyUp", function(_, key)
        if key == "V" then lastV = nil end
    end)
    input:SetScript("OnKeyDown", function(self, key)
        UI.Picker.Key(self, key)
        if key ~= "V" or not (IsControlKeyDown() or (IsMetaKeyDown and IsMetaKeyDown())) then return end
        -- Only with the text cursor in the box: the window being open, or a thread in it, isn't
        -- enough (the companion looks for the keys whenever the window is open).
        if not self:HasFocus() then return end
        local now, repeated = GetTime(), lastV and GetTime() - lastV < 0.6
        lastV = now
        if repeated then return end
        -- Once the game has pasted: no text came in, so look for an image.
        local before = self:GetText()
        C_Timer.After(0, function()
            if self:GetText() == before then requestPaste() end
        end)
    end)

    local pasteRow = CreateFrame("Frame", nil, right)
    pasteRow:SetPoint("BOTTOMLEFT", inputBg, "TOPLEFT", 0, 6)
    pasteRow:SetPoint("BOTTOMRIGHT", inputBg, "TOPRIGHT", 0, 6)
    pasteRow:SetHeight(PASTE_HEIGHT)
    pasteRow:Hide()
    local pasteChips = {}

    local function chipTooltip(self)
        Skin.Tooltip:SetOwner(self, "ANCHOR_TOP")
        Skin.Tooltip:AddLine(format("Pasted image, %d x %d", tonumber(self.image.w) or 0, tonumber(self.image.h) or 0))
        if type(self.image.bf) == "number" then Skin.Tooltip:AddLine("Click to enlarge") end
        Skin.Tooltip:AddLine("It goes with your next message. × takes it back.")
        Skin.Tooltip:Show()
    end

    -- Enlarges the large picture the companion keeps of it (bf, bw, bh: its image slot and
    -- size); one that has none, from an older companion, does nothing.
    local function chipClick(self)
        local image = self.image
        if image and type(image.bf) == "number" then
            Pictures.Zoom({ f = image.bf, w = image.bw, h = image.bh })
        end
    end

    local function pasteChip(index)
        local chip = pasteChips[index]
        if chip then return chip end
        chip = CreateFrame("Button", nil, pasteRow)
        chip.box = Skin.Box(chip, { shape = "panel", fill = "card", ring = "border" })
        chip.picture = chip:CreateTexture(nil, "ARTWORK")
        chip.picture:SetPoint("CENTER")
        chip.label = chip:CreateFontString(nil, "OVERLAY")
        chip.label:SetFontObject(Skin.fonts.small)
        chip.label:SetPoint("CENTER")
        chip.remove = Skin.CloseButton(chip, function()
            local image = chip.image
            if image then ns.Link.Send({ t = "unpaste", d = image.d, i = image.i }) end
        end)
        chip.remove:SetSize(18, 18)
        chip.remove:SetPoint("TOPRIGHT", 4, 4)
        chip:SetScript("OnEnter", chipTooltip)
        chip:SetScript("OnLeave", function() Skin.Tooltip:Hide() end)
        chip:SetScript("OnClick", chipClick)
        pasteChips[index] = chip
        return chip
    end

    -- T3's /clear: the open thread's next message starts a fresh provider session (the agent
    -- won't see the thread's earlier messages). Armed per thread, as T3 keeps it, with a
    -- notice above the box until that message goes; its × keeps the current session.
    -- Offered where the thread's T3 can do it (fc on its machine, from the companion).
    Paste.fresh = {}
    local FRESH_HEIGHT = 42
    local freshRow = CreateFrame("Frame", "T3WoWFreshNotice", right)
    freshRow:SetHeight(FRESH_HEIGHT)
    freshRow:Hide()
    Skin.Box(freshRow, { shape = "panel", fill = "card", ring = "border" })
    freshRow.title = freshRow:CreateFontString(nil, "OVERLAY")
    freshRow.title:SetFontObject(Skin.fonts.strong)
    freshRow.title:SetPoint("TOPLEFT", 10, -7)
    freshRow.title:SetPoint("RIGHT", -30, 0)
    freshRow.title:SetJustifyH("LEFT")
    freshRow.title:SetText("Your next message starts a fresh session")
    freshRow.note = freshRow:CreateFontString(nil, "OVERLAY")
    freshRow.note:SetFontObject(Skin.fonts.muted)
    freshRow.note:SetPoint("TOPLEFT", freshRow.title, "BOTTOMLEFT", 0, -3)
    freshRow.note:SetPoint("RIGHT", -30, 0)
    freshRow.note:SetJustifyH("LEFT")
    freshRow.note:SetText("The agent won't see earlier messages in this thread.")
    freshRow.keep = Skin.CloseButton(freshRow, function() Paste.Arm(false) end)
    freshRow.keep:SetPoint("TOPRIGHT", -4, -4)
    freshRow.keep:SetScript("OnEnter", function(self)
        Skin.Tooltip:SetOwner(self, "ANCHOR_TOP")
        Skin.Tooltip:AddLine("Keep the current session")
        Skin.Tooltip:Show()
    end)
    freshRow.keep:SetScript("OnLeave", function() Skin.Tooltip:Hide() end)

    -- Whether the open thread's T3 starts fresh sessions.
    function Paste.CanFresh()
        if not selected or selected.new then return false end
        local e = envById(selected.env)
        return e ~= nil and e.fc == true
    end

    -- Whether the open thread's next message starts fresh.
    function Paste.Fresh()
        local key = Paste.DraftKey()
        return key ~= nil and Paste.fresh[key] == true and Paste.CanFresh()
    end

    function Paste.Arm(on)
        local key = Paste.DraftKey()
        if not key or (on and not Paste.CanFresh()) then return end
        Paste.fresh[key] = on or nil
        UI.Refresh()
    end

    -- The images pasted for the message being written, in a row above the box; the
    -- conversation (or New Thread's choices) ends above them while there are any.
    function Paste.Render()
        local list = Paste.For(Paste.DraftKey())
        local x = 0
        for i, image in ipairs(list) do
            local chip = pasteChip(i)
            chip.image = image
            local height = PASTE_HEIGHT - 4
            local width = 64
            if type(image.f) == "number" and tonumber(image.tw) and tonumber(image.th) and tonumber(image.th) > 0 then
                width = math.min(120, math.max(24, height * image.tw / image.th))
                chip.picture:SetTexture(format("Interface\\AddOns\\T3WoW\\img\\%04d.tga", image.f))
                chip.picture:SetSize(width - 4, height - 4)
                chip.picture:Show()
                chip.label:SetText("")
            else
                chip.picture:Hide()
                chip.label:SetText(format("Image %d", i))
            end
            chip:SetSize(width, height)
            chip:ClearAllPoints()
            chip:SetPoint("BOTTOMLEFT", pasteRow, "BOTTOMLEFT", x, 0)
            chip:Show()
            x = x + width + 8
        end
        for i = #list + 1, #pasteChips do pasteChips[i]:Hide() end
        pasteRow:SetShown(#list > 0)
        local fresh = Paste.Fresh()
        local under = #list > 0 and pasteRow or inputBg
        freshRow:ClearAllPoints()
        freshRow:SetPoint("BOTTOMLEFT", under, "TOPLEFT", 0, 6)
        freshRow:SetPoint("BOTTOMRIGHT", under, "TOPRIGHT", 0, 6)
        freshRow:SetShown(fresh)
        local bottom = SIZE.composer + (#list > 0 and (PASTE_HEIGHT + 6) or 0) + (fresh and (FRESH_HEIGHT + 6) or 0)
        messageScroll:SetPoint("BOTTOMRIGHT", -26, bottom)
        newPanel:SetPoint("BOTTOMRIGHT", -26, bottom)
    end
end

-- ---------------------------------------------------------------- model, effort, permissions
-- The row inside the box, as in T3's composer: the model, its effort and, on the right, the
-- permissions. New Thread picks all three (inbox.models says what each machine offers, and
-- envs[i].dm the permissions a thread gets when none is picked); what you leave alone is
-- T3's default. An open thread's model and effort change as you pick them. T3's tools can't
-- change a thread's permissions once it exists, so there they only show. A companion
-- without inbox.sel ignores these picks: the row stays hidden rather than promise them.
-- One table, not a local each: the file is near Lua's 200 locals in one chunk.
local Selectors = {}
do
    -- A change just picked is shown until the thread's read agrees, T3 refuses it, or this passes.
    local PENDING_TIMEOUT = 20
    local MODES = {
        { id = "approval-required", name = "Supervised", icon = "lock", short = "Ask", text = "Ask before running commands and editing files." },
        { id = "auto-accept-edits", name = "Auto-accept edits", icon = "pencil", short = "Edits", text = "Apply edits without asking, and ask before running commands." },
        { id = "auto", name = "Auto", icon = "sparkle", short = "Auto", text = "Let the agent decide when it needs to ask." },
        { id = "full-access", name = "Full access", icon = "shield-off", short = "Full", text = "Allow commands and edits without prompts." },
    }
    local MODE = {}
    for _, mode in ipairs(MODES) do MODE[mode.id] = mode end
    local EFFORT_NAME = {
        low = "Low", medium = "Medium", high = "High", xhigh = "Extra high", max = "Max",
        ultra = "Ultra", persistent = "Persistent", ultracode = "Ultracode", ultrathink = "Ultrathink", auto = "Auto",
    }
    local function effortName(value) return EFFORT_NAME[value] or tostring(value):gsub("|", "||") end
    local pending -- { env, id, s, pv, m, ef, at }: a change sent for an open thread

    local function providersOn(envId)
        local index, list = envIndexById(envId), {}
        for _, p in ipairs(inbox and type(inbox.models) == "table" and inbox.models or {}) do
            if type(p) == "table" and p.e == index then list[#list + 1] = p end
        end
        return list
    end

    -- The model as the machine offers it (nil for one it doesn't list), and its provider.
    local function find(envId, pv, m)
        for _, p in ipairs(providersOn(envId)) do
            if p.id == pv then
                for _, model in ipairs(p.m or {}) do
                    if model.id == m then return model, p end
                end
                return nil, p
            end
        end
    end

    local function offers(model, effort)
        for _, value in ipairs(model and model.ef or {}) do
            if value == effort then return true end
        end
        return false
    end

    local function allows(provider, mode)
        if not provider or type(provider.rm) ~= "table" then return true end
        for _, id in ipairs(provider.rm) do
            if id == mode then return true end
        end
        return false
    end

    -- What the row shows: { new, pv, m, ef, rm }, or nil when it has nothing to show.
    local function current()
        if not selected or not inbox or not inbox.sel then return nil end
        if selected.new then
            local e = envById(selected.env)
            if not e then return nil end
            return { new = true, pv = selected.pv, m = selected.m, ef = selected.ef, rm = selected.rm or e.dm }
        end
        local view = inbox.view
        if not isSelectedView(view) or type(view.cfg) ~= "table" then return nil end
        local cfg = view.cfg
        if pending and pending.env == selected.env and pending.id == selected.id then
            local arrived = pending.pv == cfg.pv and pending.m == cfg.m and pending.ef == cfg.ef
            if not arrived and GetTime() - pending.at < PENDING_TIMEOUT then
                return { pv = pending.pv, m = pending.m, ef = pending.ef, rm = cfg.rm }
            end
            pending = nil
        end
        return cfg
    end

    Selectors.ProvidersOn = providersOn

    -- The provider the message being written goes to, when that's known.
    function Selectors.Provider()
        local c = current()
        return c and c.pv
    end

    -- Sends a new model or effort for the open thread.
    local function change(pv, m, ef)
        local blocked = blockedReason("model")
        if blocked then return UI.Notice(blocked) end
        local s = ns.Link.Send({ t = "model", e = selected.env, id = selected.id, pv = pv, md = m, ef = ef })
        if s then awaiting[s] = { kind = "model", at = GetTime() } end
        pending = { env = selected.env, id = selected.id, s = s, pv = pv, m = m, ef = ef, at = GetTime() }
        UI.Refresh()
    end

    local function chip(name, width, menu)
        menu.above = true
        local dd = dropdown(inputBg, name, width, menu)
        dd:SetHeight(22)
        dd.label:SetFontObject(Skin.fonts.muted)
        dd:Hide()
        return dd
    end

    local modelMenu = chip("T3WoWModelMenu", 150, {
        entries = function()
            local c, list = current(), {}
            if not c then return list end
            if c.new then list[1] = { text = "Default model" } end
            local providers, listed = providersOn(selected.env), false
            -- Read-only: a started thread's models only show, and the menu still opens for its permissions.
            local locked = not c.new and blockedReason("model") ~= nil
            for _, p in ipairs(providers) do
                if #providers > 1 then list[#list + 1] = { text = p.t, note = true } end
                for _, model in ipairs(p.m or {}) do
                    list[#list + 1] = { text = model.t, value = { pv = p.id, m = model.id }, note = locked }
                    listed = listed or (p.id == c.pv and model.id == c.m)
                end
            end
            -- T3 lists its usual models only; the one a thread is on stays shown.
            if not c.new and not listed and c.m then
                table.insert(list, 1, { text = c.mt or c.m:gsub("|", "||"), value = { pv = c.pv, m = c.m }, note = locked })
            end
            if #list == 0 then list[1] = { text = "No models on this machine", note = true } end
            -- As in T3, a thread that has started shows its permissions here.
            if not c.new then
                list[#list + 1] = { text = "Permissions", note = true }
                list[#list + 1] = { text = MODE[c.rm] and MODE[c.rm].name or "Default", value = { access = true } }
            end
            return list
        end,
        isSelected = function(value)
            local c = current()
            if not c or (value and value.access) then return false end
            if not value then return c.new and c.m == nil end
            return value.pv == c.pv and value.m == c.m
        end,
        pick = function(value)
            if value and value.access then return Selectors.OpenAccess(Selectors.modelMenu) end
            local c = current()
            if not c then return end
            local model, provider
            if value then model, provider = find(selected.env, value.pv, value.m) end
            local effort = offers(model, c.ef) and c.ef or nil
            if c.new then
                selected.pv, selected.m, selected.ef = value and value.pv, value and value.m, effort
                -- A mode this provider doesn't run goes back to the default.
                if selected.rm and not allows(provider, selected.rm) then selected.rm = nil end
                UI.Refresh()
            elseif value and (value.pv ~= c.pv or value.m ~= c.m) then
                change(value.pv, value.m, effort)
            end
        end,
    })
    Selectors.modelMenu = modelMenu

    -- New Thread's machine, under the box as in T3. A thread that has started stays on its own.
    local machineMenu = chip("T3WoWMachineMenu", 190, {
        entries = function()
            local list = {}
            for _, e in ipairs(inbox and inbox.envs or {}) do list[#list + 1] = { text = e.name, value = e.id } end
            if #list == 0 then list[1] = { text = "No machines linked: link one in T3", note = true } end
            return list
        end,
        isSelected = function(id) return composing() and selected.env == id end,
        pick = function(id)
            if not composing() or selected.env == id then return end
            -- Another machine offers other models: what was picked for this one goes.
            selected.env, selected.project = id, nil
            selected.pv, selected.m, selected.ef, selected.rm = nil, nil, nil, nil
            UI.Refresh()
        end,
    })
    machineMenu:SetPoint("TOPLEFT", inputBg, "BOTTOMLEFT", 2, -6)

    local EFFORT_WIDTH, PERMISSION_WIDTH = 96, 148
    local effortMenu = chip("T3WoWEffortMenu", EFFORT_WIDTH, {
        entries = function()
            local c, list = current(), {}
            local model = c and find(selected.env, c.pv, c.m)
            if not model then return list end
            if c.new then list[1] = { text = "Default" } end
            for _, value in ipairs(model.ef or {}) do
                list[#list + 1] = { text = effortName(value), value = value }
            end
            return list
        end,
        isSelected = function(value)
            local c = current()
            return c ~= nil and c.ef == value
        end,
        pick = function(value)
            local c = current()
            if not c then return end
            if c.new then
                selected.ef = value
                UI.Refresh()
            elseif value ~= c.ef then
                change(c.pv, c.m, value)
            end
        end,
    })

    -- Model, effort, then Send or Stop run along the bottom of the card, from its right edge.
    function Selectors.PlaceRow(button, force)
        local effort = Selectors.effortShown
        effortMenu:ClearAllPoints()
        effortMenu:SetPoint("RIGHT", force or button, "LEFT", -6, 0)
        modelMenu:ClearAllPoints()
        modelMenu:SetPoint("RIGHT", effort and effortMenu or force or button, "LEFT", -6, 0)
        local used = 22 + button:GetWidth() + (force and force:GetWidth() + 6 or 0) + (effort and (EFFORT_WIDTH + 6) or 0)
        modelMenu:SetWidth(math.min(220, math.max(force and 64 or 110, inputBg:GetWidth() - used)))
    end

    local permissionMenu = chip("T3WoWPermissionMenu", PERMISSION_WIDTH, {})
    permissionMenu:SetPoint("TOPRIGHT", inputBg, "BOTTOMRIGHT", -2, -6)
    permissionMenu.icon = Skin.Glyph(permissionMenu, "lock", 14, "muted", "OVERLAY")
    permissionMenu.icon:SetPoint("LEFT", 8, 0)

    local known = UI.GlyphKnown

    local POPOVER_WIDTH, SEGMENT_HEIGHT = 300, 28
    local popover = CreateFrame("Frame", "T3WoWPermissions", UIParent)
    popover:SetFrameStrata("FULLSCREEN_DIALOG")
    popover:SetFrameLevel(20)
    popover:SetClampedToScreen(true)
    popover:EnableMouse(true)
    popover:SetWidth(POPOVER_WIDTH)
    Skin.Box(popover, { shape = "panel", fill = "card", ring = "border", ringLayer = "BORDER" })
    popover:Hide()
    -- A click anywhere else closes it, as with the dropdown lists.
    local catcher = CreateFrame("Button", nil, UIParent)
    catcher:SetFrameStrata("FULLSCREEN_DIALOG")
    catcher:SetFrameLevel(10)
    catcher:SetAllPoints(UIParent)
    catcher:RegisterForClicks("AnyUp")
    catcher:SetScript("OnClick", function() popover:Hide() end)
    catcher:Hide()
    popover:SetScript("OnHide", function() catcher:Hide() end)
    popupTakesEscape(popover)

    local heading = popover:CreateFontString(nil, "OVERLAY")
    heading:SetFontObject(Skin.fonts.muted)
    heading:SetPoint("TOPLEFT", 12, -10)
    heading:SetText("Permissions")
    local name = popover:CreateFontString(nil, "OVERLAY")
    name:SetFontObject(Skin.fonts.strong)
    name:SetPoint("TOPLEFT", 12, -66)
    name:SetJustifyH("LEFT")
    local description = popover:CreateFontString(nil, "OVERLAY")
    description:SetFontObject(Skin.fonts.muted)
    description:SetPoint("TOPLEFT", 12, -84)
    description:SetWidth(POPOVER_WIDTH - 24)
    description:SetJustifyH("LEFT")
    description:SetWordWrap(true)
    local locked = popover:CreateFontString(nil, "OVERLAY")
    locked:SetFontObject(Skin.fonts.small)
    locked:SetPoint("TOPLEFT", 12, -118)
    locked:SetWidth(POPOVER_WIDTH - 24)
    locked:SetJustifyH("LEFT")
    locked:SetWordWrap(true)
    locked:SetText("A thread keeps the permissions it started with here. To change them, use T3.")
    local openT3 = button(popover, "Open in T3", 110, function()
        popover:Hide()
        if selected and not selected.new then openInT3(selected.id, selected.env) end
    end)
    openT3:SetPoint("BOTTOMRIGHT", -12, 10)

    local function describe(mode)
        name:SetText(mode and mode.name or "Default")
        description:SetText(mode and mode.text or "T3 sets it from this machine and your sign-in.")
    end

    local function describeCurrent()
        local c = current()
        describe(c and MODE[c.rm])
    end

    local segments = {}
    local segmentWidth = (POPOVER_WIDTH - 24) / #MODES
    for index, mode in ipairs(MODES) do
        local segment = CreateFrame("Button", nil, popover)
        segment:SetSize(segmentWidth - 2, SEGMENT_HEIGHT)
        segment:SetPoint("TOPLEFT", 12 + (index - 1) * segmentWidth + 1, -30)
        segment.mode = mode
        segment.lit = Skin.Box(segment, { shape = "control", fill = "selected", ring = "selectedRing" })
        segment.lit:Hide()
        segment.glyph = Skin.Glyph(segment, mode.icon, 16, "muted", "OVERLAY")
        segment.glyph:SetPoint("CENTER")
        -- What it says when the game has no icon file yet.
        segment.short = segment:CreateFontString(nil, "OVERLAY")
        segment.short:SetFontObject(Skin.fonts.muted)
        segment.short:SetPoint("CENTER")
        segment.short:SetText(mode.short)
        segment.short:Hide()
        segment:SetScript("OnClick", function(self)
            if not selected or not selected.new then return end
            selected.rm = self.mode.id
            UI.Refresh()
        end)
        segment:SetScript("OnEnter", function(self) describe(self.mode) end)
        segment:SetScript("OnLeave", describeCurrent)
        Skin.Hover(segment)
        segments[index] = segment
    end

    local function renderPopover(c)
        local provider = select(2, find(selected.env, c.pv, c.m))
        for _, segment in ipairs(segments) do
            local on = segment.mode.id == c.rm
            local open = c.new and allows(provider, segment.mode.id)
            segment.lit:SetShown(on)
            segment:SetEnabled(open and true or false)
            local drawn = known(segment.glyph)
            segment.glyph:SetShown(drawn)
            segment.short:SetShown(not drawn)
            Skin.SetGlyphColor(segment.glyph, on and "text" or (open and "muted" or "dim"))
        end
        describe(MODE[c.rm])
        locked:SetShown(not c.new)
        openT3:SetShown(not c.new)
        popover:SetHeight(c.new and 122 or 192)
    end

    -- Opens over what was clicked: the chip in New Thread, the model's menu in a thread.
    function Selectors.OpenAccess(anchor)
        if popover:IsShown() then return popover:Hide() end
        local c = current()
        if not c then return end
        popover:ClearAllPoints()
        popover:SetPoint("BOTTOMRIGHT", anchor, "TOPRIGHT", 0, 4)
        renderPopover(c)
        catcher:Show()
        popover:Show()
    end
    permissionMenu:SetScript("OnClick", function(self) Selectors.OpenAccess(self) end)
    permissionMenu:SetScript("OnHide", function() popover:Hide() end)
    modelMenu:HookScript("OnHide", function() popover:Hide() end)

    -- The box at the bottom of a thread; in New Thread, in the middle under T3's question,
    -- no wider than it reads well. The card reaches past the text area (see inputBg), so
    -- the offsets are for the card and what's over and under it to be centered as a whole.
    function Selectors.PlaceBox(centered)
        inputScroll:ClearAllPoints()
        if not centered then
            inputScroll:SetPoint("BOTTOMLEFT", 28, 48)
            inputScroll:SetPoint("BOTTOMRIGHT", -40, 48)
            input:SetWidth(messageWidth() - 24)
            return
        end
        local textWidth = math.max(320, math.min(680, right:GetWidth() - 60)) - 36
        inputScroll:SetWidth(textWidth)
        inputScroll:SetPoint("CENTER", right, "CENTER", -8, -43)
        input:SetWidth(textWidth)
        -- Pasted images sit right over the box: the project moves up for them.
        local raise = 14 + (#Paste.For("new") > 0 and Paste.rowHeight or 0)
        local both = selected.project ~= nil
        projectMenu:SetWidth(both and 200 or 240)
        projectMenu:ClearAllPoints()
        workspaceMenu:ClearAllPoints()
        if both then
            projectMenu:SetPoint("BOTTOMRIGHT", inputBg, "TOP", -3, raise)
            workspaceMenu:SetPoint("BOTTOMLEFT", inputBg, "TOP", 3, raise)
        else
            projectMenu:SetPoint("BOTTOM", inputBg, "TOP", 0, raise)
        end
        newPanel.heading:ClearAllPoints()
        newPanel.heading:SetPoint("BOTTOM", inputBg, "TOP", 0, raise + 38)
    end

    function Selectors.Render()
        local composingNew = composing() and true or false
        Selectors.PlaceBox(composingNew)
        machineMenu:SetShown(composingNew)
        if composingNew then
            local e = envById(selected.env)
            local noMachines = #(inbox and inbox.envs or {}) == 0
            machineMenu:SetLabel(e and e.name or (noMachines and "|cffff4040none linked|r" or "|cffff4040no longer linked: pick another|r"))
        end
        local c = current()
        if not c then
            modelMenu:Hide()
            effortMenu:Hide()
            permissionMenu:Hide()
            Selectors.effortShown = false
            return
        end
        local model = find(selected.env, c.pv, c.m)
        -- A started thread's permissions are in this menu, so it shows even with no models.
        modelMenu:SetShown(not c.new or c.m ~= nil or #providersOn(selected.env) > 0)
        modelMenu:SetLabel(model and model.t or c.mt or (c.m and c.m:gsub("|", "||")) or "Default model")
        Selectors.effortShown = model ~= nil and type(model.ef) == "table" and #model.ef > 0
        effortMenu:SetShown(Selectors.effortShown)
        effortMenu:SetLabel(c.ef and effortName(c.ef) or "Default")
        local changeable = c.new or not blockedReason("model")
        effortMenu:SetEnabled(changeable and true or false)
        local mode = MODE[c.rm]
        permissionMenu:SetShown(c.new and true or false)
        permissionMenu:SetLabel(mode and mode.name or "Default")
        Skin.SetGlyphFile(permissionMenu.icon, mode and mode.icon or "lock")
        local drawn = known(permissionMenu.icon)
        permissionMenu.icon:SetShown(drawn)
        permissionMenu.label:SetPoint("LEFT", drawn and 26 or 9, 0)
        if popover:IsShown() then renderPopover(c) end
    end

    -- T3 refused the change: back to what the thread really runs on.
    function Selectors.Refused(s)
        if pending and pending.s == s then pending = nil end
    end

    function Selectors.Forget() pending = nil end
end

-- ---------------------------------------------------------------- copying
-- The copy box: a message (Shift-click or right-click it, or its icon when the companion
-- can't copy) opens over the conversation in a read-only box, highlighted: Ctrl+C copies it
-- (or the part you select), and closes the box, as does Escape.
local copyBox = CreateFrame("Frame", nil, right)
copyBox:SetPoint("TOPLEFT", messageScroll, -8, 8)
copyBox:SetPoint("BOTTOMRIGHT", messageScroll, 24, -8)
Skin.Box(copyBox, { shape = "panel", fill = "card", ring = "focus" })
copyBox:SetFrameLevel(messageScroll:GetFrameLevel() + 20)
copyBox:EnableMouse(true)
copyBox:Hide()
local copyHelp = copyBox:CreateFontString(nil, "OVERLAY")
copyHelp:SetFontObject(Skin.fonts.small)
copyHelp:SetPoint("TOPLEFT", 12, -12)
-- The Mac client copies with Cmd+C; Ctrl+C there copies nothing.
copyHelp:SetText((IsMacClient and IsMacClient()) and "Cmd+C copies the highlighted text. Escape closes." or "Ctrl+C copies the highlighted text. Escape closes.")
local copyClose = Skin.CloseButton(copyBox, function() copyBox:Hide() end)
copyClose:SetPoint("TOPRIGHT", -4, -4)
local copyScroll = CreateFrame("ScrollFrame", nil, copyBox, "UIPanelScrollFrameTemplate")
copyScroll:SetPoint("TOPLEFT", 12, -32)
copyScroll:SetPoint("BOTTOMRIGHT", -24, 10)
Skin.ScrollBar(copyScroll)
local copyEdit = CreateFrame("EditBox", nil, copyScroll)
copyEdit:SetMultiLine(true)
copyEdit:SetAutoFocus(false)
copyEdit:SetFontObject(Skin.fonts.text)
copyEdit:SetMaxLetters(0)
copyEdit:SetWidth(messageWidth() - 8)
copyScroll:SetScrollChild(copyEdit)
copyEdit:SetScript("OnEscapePressed", function() copyBox:Hide() end)
-- Read-only: whatever is typed puts the message back.
copyEdit:SetScript("OnTextChanged", function(self, userInput)
    if userInput then
        self:SetText(copyBox.text or "")
        self:HighlightText()
    end
end)
copyEdit:SetScript("OnKeyDown", function(_, key)
    if key == "C" and (IsControlKeyDown() or (IsMetaKeyDown and IsMetaKeyDown())) then
        C_Timer.After(0.1, function() copyBox:Hide() end) -- after the game has copied
    end
end)
copyBox:SetScript("OnHide", function() copyEdit:ClearFocus() end)
messageScroll:HookScript("OnHide", function() copyBox:Hide() end)

-- Messages come as game text: color codes go, and doubled pipes are single again.
function openCopy(text)
    copyBox.text = ((text or ""):gsub("||", "\1"):gsub("|c%x%x%x%x%x%x%x%x", ""):gsub("|r", ""):gsub("\1", "|"))
    copyEdit:SetWidth(messageWidth() - 8)
    copyEdit:SetText(copyBox.text)
    copyBox:Show()
    copyScroll:SetVerticalScroll(0)
    copyEdit:SetFocus()
    copyEdit:HighlightText()
end

local function sendCurrent()
    local text = UI.BoxText(input):gsub("^%s+", ""):gsub("%s+$", "")
    -- /clear on its own is T3's: it arms a fresh session for the next message, sending
    -- nothing (never an answer to a question).
    if text == "/clear" and Paste.CanFresh() then
        input:SetText("")
        Paste.Arm(true)
        return
    end
    -- While the agent waits on a question, Send (and Enter) answers it.
    if pendingAsk() then
        if sendAnswer(text) and text ~= "" then input:SetText("") end
        UI.Refresh()
        return
    end
    -- Pasted images can go on their own.
    local images = #Paste.For(Paste.DraftKey())
    if (text == "" and images == 0) or not selected then return end
    local fresh = Paste.Fresh()
    if fresh and images > 0 then
        UI.Notice("A fresh session can't start with pasted images: send words first, or × the notice to keep this session.")
        return
    end
    local blocked = blockedReason(selected.new and "new" or "send")
    if blocked then
        UI.Notice(blocked)
        return
    end
    -- What was picked may have gone since (a machine unlinked, a project removed): then
    -- nothing is sent and the text stays.
    if not envById(selected.env) then
        local noMachines = #(inbox and inbox.envs or {}) == 0
        UI.Notice(not selected.new and "That thread's machine isn't linked any more."
            or noMachines and "No machine to start it on: link one in T3."
            or "That machine isn't linked any more: pick another with Machine.")
        return
    end
    if selected.new and selected.project and not selectedProject() then
        UI.Notice("That project is gone: pick another with Project.")
        return
    end
    local command = selected.new
        and { t = "new", e = selected.env, p = selected.project, w = (selected.project and UI.InWorktree()) or nil, m = UI.Picker.Expand(text),
            pv = selected.pv, md = selected.m, ef = selected.ef, rm = selected.rm }
        or { t = "send", e = selected.env, id = selected.id, m = UI.Picker.Expand(text), fc = fresh or nil }
    local fits, why = ns.Link.Fits(command)
    if not fits then
        UI.Notice(why or "That message is too long to send from the game: shorten it.")
        return
    end
    local s = ns.Link.Send(command)
    if s then awaiting[s] = { kind = command.t, text = text, at = GetTime(), fresh = fresh and Paste.DraftKey() or nil } end
    -- Spent on this message; it comes back armed if T3 refuses it.
    if fresh then Paste.fresh[Paste.DraftKey()] = nil end
    if selected.new then
        UI.Notice("Starting a new thread…")
    elseif text ~= "" then
        echo = { id = selected.id, text = text, sent = command.m, s = s, images = images, fresh = fresh }
    end
    input:SetText("")
    UI.Refresh()
end

UI.SendCurrent = sendCurrent

-- ---------------------------------------------------------------- the / $ and @ picker
-- As in T3's composer: / at the start of a word lists the provider's commands and skills,
-- $ lists its skills, and @ lists your other machines and the machine's models. What you pick goes into the
-- box as text, the way T3's own composer writes it, and T3 finds it there. MCP doesn't say what
-- a provider offers, so inbox.picks comes from T3's cache on this computer ({ e = machine, pv =
-- provider, c = { { n = name, d = description, c = runs as /name, s = runs as $name } } });
-- other machines have no list. Each update costs one of the session's 200, so the list comes
-- once and is filtered here. It follows the end of the text only: where the game counts the
-- cursor in bytes or in letters doesn't matter that way, and a pick needs no cursor math.
do
    local Picker = UI.Picker
    local MAX_ROWS, ROW_HEIGHT, PAD = 8, 22, 4
    local list = CreateFrame("Frame", "T3WoWPicker", frame)
    list:SetFrameStrata("FULLSCREEN_DIALOG")
    list:SetPoint("BOTTOMLEFT", inputBg, "TOPLEFT", 0, 4)
    list:SetPoint("BOTTOMRIGHT", inputBg, "TOPRIGHT", 0, 4)
    list:EnableMouse(true)
    list:Hide()
    Skin.Box(list, { shape = "control", fill = "card", ring = "border", ringLayer = "BORDER" })

    local rows, shown, active, tokenBytes, owner = {}, {}, 1, 0, nil

    local function paint()
        for index, item in ipairs(shown) do
            local r = rows[index]
            r.label:SetText(item.text)
            r.note:SetText(item.note or "")
            if index == active then r.lit:Show() else r.lit:Hide() end
            r:Show()
        end
        for index = #shown + 1, #rows do rows[index]:Hide() end
        list:SetHeight(#shown * ROW_HEIGHT + 2 * PAD)
    end

    local function row(index)
        if rows[index] then return rows[index] end
        local r = CreateFrame("Button", nil, list)
        r:SetHeight(ROW_HEIGHT)
        r:SetPoint("TOPLEFT", PAD, -PAD - (index - 1) * ROW_HEIGHT)
        r:SetPoint("TOPRIGHT", -PAD, -PAD - (index - 1) * ROW_HEIGHT)
        r.lit = Skin.Box(r, { shape = "control", fill = "hover", layer = "BORDER", sub = 0 })
        r.lit:Hide()
        r.label = r:CreateFontString(nil, "OVERLAY")
        r.label:SetFontObject(Skin.fonts.text)
        r.label:SetPoint("LEFT", 8, 0)
        r.label:SetWordWrap(false)
        r.note = r:CreateFontString(nil, "OVERLAY")
        r.note:SetFontObject(Skin.fonts.small)
        r.note:SetPoint("LEFT", r.label, "RIGHT", 10, 0)
        r.note:SetPoint("RIGHT", -8, 0)
        r.note:SetJustifyH("LEFT")
        r.note:SetWordWrap(false)
        r:SetScript("OnEnter", function()
            active = index
            paint()
        end)
        r:SetScript("OnClick", function() Picker.Accept(index) end)
        rows[index] = r
        return r
    end

    -- Your other machines. Only from a thread on this T3's own machine: a linked machine's
    -- agent may have no link back to the others.
    local function machines()
        local found, own = {}, inbox and inbox.envs and inbox.envs[1]
        if not selected or not own or selected.env ~= own.id then return found end
        for _, e in ipairs(inbox.envs) do
            if e ~= own and e.ok and e.id ~= "" then found[#found + 1] = e end
        end
        return found
    end

    -- Further into a message a skill is written as $name, which T3 runs from anywhere.
    local function candidates(mark, leading)
        local found, seen = {}, {}
        if mark == "@" then
            for _, e in ipairs(machines()) do
                found[#found + 1] = { key = e.name, text = "@" .. e.name, note = "Machine" }
            end
            return found
        end
        local index, provider = envIndexById(selected.env), Selectors.Provider()
        -- T3's /clear stands in for the provider's, which would clear a session T3 still
        -- treats as live. Only at the start, as a command; not in New Thread, which starts
        -- fresh anyway.
        local machine = envById(selected.env)
        local fresh = machine ~= nil and machine.fc == true
        if Paste.CanFresh() and mark == "/" and leading then
            found[#found + 1] = { key = "clear", text = "/clear", note = "Start a fresh session; earlier messages stay visible", fresh = true }
        end
        for _, p in ipairs(inbox and type(inbox.picks) == "table" and inbox.picks or {}) do
            if type(p) == "table" and p.e == index and (not provider or p.pv == provider) then
                for _, c in ipairs(type(p.c) == "table" and p.c or {}) do
                    if not seen[c.n] and (mark == "/" or c.s) and not (fresh and c.n == "clear" and not c.s) then
                        seen[c.n] = true
                        local slash = mark == "/" and c.c and (leading or not c.s) and not (fresh and c.n == "clear")
                        found[#found + 1] = { key = c.n, text = (slash and "/" or "$") .. c.n, note = c.d, pick = c }
                    end
                end
            end
        end
        return found
    end

    -- WoW's string library works in bytes. Keep the original bytes for insertion and
    -- use T3's two different spellings only for comparison.
    local chars = "[^\128-\191][\128-\191]*"
    local data = ns.PickerText or {} -- a reload before WoW has found the new file
    local function contains(set, ch)
        return set and ch and ch ~= "" and set:find(ch, 1, true)
    end
    local function boundary(ch)
        return ch == "" or ch:find("%s") or contains(data.spaces, ch) or contains(data.punctuation, ch)
    end
    local function currency(ch)
        return ch == "$" or contains(data.currency, ch)
    end

    local lower, compose, fold
    local function readPairs(letters)
        local map = {}
        for a, b in (letters or ""):gmatch("(" .. chars .. ")(" .. chars .. ")") do map[a] = b end
        return map
    end

    -- Modern Hangul has 19 initial, 21 vowel and 28 final choices. Build just the
    -- syllable in the query instead of shipping 11,172 more composition entries.
    local function hangul(a, b)
        if #a ~= 3 or #b ~= 3 or b:byte() ~= 225 then return end
        local function code(c) return (c:byte() - 224) * 4096 + (c:byte(2) - 128) * 64 + c:byte(3) - 128 end
        local left, right, syllable = code(a), code(b)
        if left >= 0x1100 and left <= 0x1112 and right >= 0x1161 and right <= 0x1175 then
            syllable = 0xAC00 + ((left - 0x1100) * 21 + right - 0x1161) * 28
        elseif left >= 0xAC00 and left <= 0xD7A3 and (left - 0xAC00) % 28 == 0 and right >= 0x11A8 and right <= 0x11C2 then
            syllable = left + right - 0x11A7
        else return end
        return string.char(224 + floor(syllable / 4096), 128 + floor(syllable / 64) % 64, 128 + syllable % 64)
    end

    -- folds: "all" as T3 folds a machine's name, "latin" as its foldSearchText does, which
    -- leaves the marks of other scripts; nil keeps every mark.
    local function searchText(text, folds)
        if not text:find("[\128-\255]") then return text:lower() end
        if not lower then
            lower, compose, fold = readPairs(data.lower), {}, readPairs(data.fold)
            for pair, letter in (data.compose or ""):gmatch("(" .. chars .. chars .. ")(" .. chars .. ")") do
                compose[pair] = letter
            end
        end
        local result = {}
        for ch in text:gmatch(chars) do
            local c = lower[ch] or ch:lower()
            local previous = result[#result]
            local combined = previous and (compose[previous .. c] or hangul(previous, c))
            if combined then result[#result] = combined else result[#result + 1] = c end
        end
        if folds then
            for i, c in ipairs(result) do
                local base = fold[c]
                if base and (folds == "all" or base:find("^[a-z]$") or base == "σ") then result[i] = base end
            end
        end
        return table.concat(result)
    end

    -- composerTrigger's amounts include ranges, tax and rates, even partway through
    -- typing one. Keep digit-led skill names ($5k-run) searchable.
    local function price(query)
        if not query:find("^%.?%d") then return false end
        local rest = query:gsub("[\194-\244][\128-\191]*", function(ch)
            if currency(ch) then return "$" end
            if ch == "–" then return "-" end
            if contains("«“‘‹’”»›…", ch) then return '"' end
        end)
        local function amount(s)
            s = s:gsub("^%d[%d,._]*", "")
            local suffix = s:match("^[kK]") or s:match("^[mMbBtT]n?") or s:match("^[eE]%d+") or ""
            return s:sub(#suffix + 1)
        end
        rest = amount(rest:gsub("^%.", ""))
        if rest:sub(1, 1) == "-" then
            rest = rest:gsub("^%-%$?", "")
            if rest:find("^%d") then rest = amount(rest) end
        end
        if rest:sub(1, 1) == "+" then rest = rest:gsub("^%+%a*", "") else rest = rest:gsub("^%%", "") end
        local at = 1
        while rest:sub(at, at) == "/" do
            at = rest:match("^/%d+%.%d+%a*()", at) or rest:match("^/%d*%a*()", at)
        end
        return rest:find("^[.,;:!?)*~\"']*$", at) ~= nil
    end

    -- A full-width or Arabic punctuation mark can start another mention without a
    -- space. A mark inside a machine name belongs to it until the next mention.
    local function parse(text)
        local token = text:sub(text:match("^.*%s()") or 1)
        local word, previous, machine, skill = 1, ""
        for at, ch in token:gmatch("()(" .. chars .. ")") do
            if contains(data.spaces, ch) then
                word, machine, skill = at + #ch, nil, nil
            elseif ch == "@" and boundary(previous) then
                machine = at
            elseif currency(ch) and boundary(previous) then
                skill = at
            elseif contains(data.punctuation, ch) then
                skill = nil
            end
            previous = ch
        end
        if token:sub(word, word) == "/" then
            if not token:find("[/\\]", word + 1) then
                local leading = true
                for ch in text:sub(1, #text - #token + word - 1):gmatch(chars) do
                    if not ch:find("%s") and not contains(data.spaces, ch) then leading = false; break end
                end
                return "/", token:sub(word + 1), token:sub(word), leading
            end
        elseif skill then
            local query = token:sub(skill + #token:match(chars, skill))
            if not price(query) then return "$", query, token:sub(skill) end
        elseif machine then
            return "@", token:sub(machine + 1), token:sub(machine)
        end
    end

    -- T3's searchRanking scores smaller matches earlier. Only the model picker
    -- ignores the position of a match and the length of the field.
    local function fieldScore(field, word, base, fuzzy, model)
        if field == "" then return nil end
        if field == word then return base end
        local penalty = model and 0 or math.min(64, #field - #word)
        if field:sub(1, #word) == word then return base + 2 + penalty end
        local at = field:find(word, 1, true)
        if at then
            local edge
            for _, marker in ipairs({ " ", "-", "_", "/" }) do
                local pos = field:find(marker .. word, 1, true)
                if pos and (not edge or pos < edge) then edge = pos end
            end
            return base + (edge and 4 or 6) + penalty + (model and 0 or (edge or at - 1) * 2)
        end
        if not fuzzy or #word < 3 then return nil end
        -- In order, with gaps: three for each letter skipped between, one for the span.
        local first, last = nil, 0
        for ch in word:gmatch(chars) do
            local pos = field:find(ch, last + 1, true)
            if not pos then return nil end
            first, last = first or pos, pos + #ch - 1
        end
        return fuzzy + penalty + (model and 0 or (first - 1) * 2) + (last - first + 1 - #word) * 4
    end

    -- Like providerSkillSearch: search the name and label first, descriptions next,
    -- then abbreviations of the name or label (gfc for gh-fix-ci). Skills keep accents, as in
    -- T3; a /command's name ignores them (folded is q without), but exactly as typed is first.
    local function skillScore(item, q, folded)
        local pick, name, best = item.pick, searchText(item.key), nil
        local fuzzy = pick and pick.s and 100
        if item.text:sub(1, 1) == "/" then
            best = fieldScore(searchText(item.key, "latin"), folded, 0, fuzzy)
            if best == 0 and name ~= q then best = 1 end
        else
            best = fieldScore(name, q, 0, fuzzy)
        end
        if not pick or not pick.s then return best end
        local function score(value, base, fuzzy)
            if not value then return end
            local rank = fieldScore(searchText(value), q, base, fuzzy)
            if rank and (not best or rank < best) then best = rank end
        end
        score(pick.label, 1, 110)
        score(pick.short, 20)
        score(pick.desc or pick.d, 30)
        return best
    end

    local function matching(items, query, mark)
        local machine = mark == "@"
        local q, folded, found = searchText(query, machine and "all"), searchText(query, "latin"), {}
        for _, item in ipairs(items) do
            if q == "" then
                item.rank = 0
            elseif machine then
                item.rank = searchText(item.key, "all"):find(q, 1, true)
            else
                item.rank = skillScore(item, q, folded)
            end
            if item.rank then found[#found + 1] = item end
        end
        table.sort(found, function(a, b)
            if a.rank ~= b.rank then return a.rank < b.rank end
            return a.key < b.key
        end)
        for index = #found, MAX_ROWS + 1, -1 do found[index] = nil end
        return found
    end

    -- Whether word starts a word of text: at its start, or after something not a letter or digit.
    local function startsWord(text, word)
        local from = 1
        while true do
            local at = text:find(word, from, true)
            if not at then return false end
            local before = at > 1 and text:byte(at - 1)
            if not before or (before < 128 and not string.char(before):find("%w")) then return true end
            from = at + 1
        end
    end

    -- A reference T3 would read back: an instance id as T3 makes them, a model id without
    -- spaces, quotes, commas or the game's escape character.
    local function referable(pv, id)
        return type(pv) == "string" and pv:find("^%a[%w_%-]*$") ~= nil
            and type(id) == "string" and id ~= "" and not id:find("[%s,\"'|]")
    end

    -- The models of a machine's providers (inbox.models) an @ query asks for, best first, at
    -- most MAX_ROWS: { pv, id, name, provider }. Pure, for the tests.
    function Picker.Models(providers, query)
        local trim = function(s) return (s:gsub("^%s+", ""):gsub("%s+$", "")) end
        local typed = searchText(query, "latin")
        local spaced = trim(typed:gsub("[:/]+", " "))
        local unhyphenated = trim(spaced:gsub("%-+", " "))
        if #unhyphenated:gsub("%s+", "") < 2 then return {} end
        local candidates = {}
        for _, p in ipairs(providers or {}) do
            for _, model in ipairs(type(p) == "table" and type(p.m) == "table" and p.m or {}) do
                if referable(p.id, model.id) then
                    local name = tostring(model.t or model.id):gsub("||", "|")
                    candidates[#candidates + 1] = {
                        pv = p.id, id = model.id, name = tostring(model.t or model.id), provider = tostring(p.t or p.id),
                        fields = {
                            searchText(name, "latin"), tostring(p.dk or p.id):lower(),
                            searchText(tostring(p.t or p.id):gsub("||", "|"), "latin"), searchText(model.id, "latin"),
                        },
                    }
                end
            end
        end
        for _, words in ipairs(unhyphenated == spaced and { spaced } or { spaced, unhyphenated }) do
            local list = {}
            for w in words:gmatch("%S+") do list[#list + 1] = w end
            local ranked = {}
            for order, c in ipairs(candidates) do
                local haystack = table.concat(c.fields, " ")
                local fields = { c.fields[1], c.fields[2], c.fields[3], table.concat(c.fields, " ", 1, 3), c.fields[4] }
                local literal = true
                for _, w in ipairs(list) do literal = literal and startsWord(haystack, w) end
                if literal then
                    local score = 0
                    if typed == c.fields[4] or table.concat(list, " ") == c.fields[1]:gsub("%s+", " ") then
                        score = -1000
                    else
                        for _, w in ipairs(list) do
                            local best
                            for index, field in ipairs(fields) do
                                local base = (index - 1) * 10
                                local s = fieldScore(field, w, base, base + 100, true)
                                if s and (not best or s < best) then best = s end
                            end
                            score = score + best
                        end
                    end
                    c.score, c.order = score, order
                    ranked[#ranked + 1] = c
                end
            end
            if #ranked > 0 then
                table.sort(ranked, function(a, b)
                    if a.score ~= b.score then return a.score < b.score end
                    return a.order < b.order
                end)
                for index = #ranked, MAX_ROWS + 1, -1 do ranked[index] = nil end
                return ranked
            end
        end
        return {}
    end

    -- How each of a machine's models reads in the box while you write: @ and its name, as
    -- T3's chip shows it, and what goes out in its place, model:<instance>/<model>. A name
    -- two models share (or a machine's) says its provider too; still not one of a kind, or
    -- not something the box can show, it stays as the reference. Keyed by "pv/id". Pure, for
    -- the tests: providers as inbox.models carries them, taken the machines' names.
    function Picker.ModelTokens(providers, taken)
        local list, count = {}, {}
        local function bump(token) count[token:lower()] = (count[token:lower()] or 0) + 1 end
        for _, name in ipairs(taken or {}) do bump("@" .. name) end
        for _, p in ipairs(providers or {}) do
            for _, model in ipairs(type(p) == "table" and type(p.m) == "table" and p.m or {}) do
                if referable(p.id, model.id) then
                    local name = tostring(model.t or ""):gsub("^%s+", ""):gsub("%s+$", "")
                    local entry = { key = p.id .. "/" .. model.id, reference = "model:" .. p.id .. "/" .. model.id, name = name,
                        provider = tostring(p.t or p.id):gsub("^%s+", ""):gsub("%s+$", "") }
                    list[#list + 1] = entry
                    if name ~= "" then bump("@" .. name) end
                end
            end
        end
        local readable = function(text) return text ~= "" and not text:find("[|\n\r]") end
        local byKey, qualified = {}, {}
        for _, entry in ipairs(list) do
            entry.token = entry.reference
            if readable(entry.name) and count[("@" .. entry.name):lower()] == 1 then
                entry.token = "@" .. entry.name
            elseif readable(entry.name) and readable(entry.provider) then
                entry.token = "@" .. entry.name .. " (" .. entry.provider .. ")"
                qualified[entry.token:lower()] = (qualified[entry.token:lower()] or 0) + 1
            end
            byKey[entry.key] = entry
        end
        for _, entry in ipairs(list) do
            local lower = entry.token:lower()
            if entry.token ~= entry.reference and ((qualified[lower] or 0) > 1 or (count[lower] and entry.token ~= "@" .. entry.name)) then
                entry.token = entry.reference
            end
        end
        return byKey, list
    end

    local function machineNames()
        local names = {}
        for _, e in ipairs(machines()) do names[#names + 1] = e.name end
        return names
    end

    -- The thread's machine's models for an @ query, best first, as T3 0.1.8 ranks them
    -- (composer-model-mentions): every word typed starts a word of the model's or provider's
    -- name or the model's ID, and two letters at least. A pick writes @ and the model's
    -- name, which goes out as model:<instance>/<model>: it names a model for the agent and
    -- switches nothing.
    local function models(query)
        local providers = Selectors.ProvidersOn(selected.env)
        local list, tokens = Picker.Models(providers, query), Picker.ModelTokens(providers, machineNames())
        for _, m in ipairs(list) do
            local entry = tokens[m.pv .. "/" .. m.id]
            m.text, m.insert, m.note = m.name, entry and entry.token or ("model:" .. m.pv .. "/" .. m.id), m.provider
        end
        return list
    end

    -- Says whether it was open.
    function Picker.Close()
        local was = list:IsShown()
        list:Hide()
        return was
    end

    -- Only for what you type: the box filled back in after a failed send opens nothing.
    function Picker.Update(userInput)
        local text = input:GetText()
        -- Off by one at most is still the end: the game may not have moved the cursor yet.
        local away = input:GetCursorPosition() < (strlenutf8 or string.len)(text) - 1
        if not userInput or not selected or pendingAsk() or away then return Picker.Close() end
        local mark, query, token, leading = parse(text)
        local found = mark and matching(candidates(mark, leading), query, mark) or {}
        if mark == "@" then
            -- Machines first, then models, as in T3.
            for _, m in ipairs(models(query)) do
                if #found >= MAX_ROWS then break end
                found[#found + 1] = m
            end
        end
        if #found == 0 then return Picker.Close() end
        shown, active, tokenBytes, owner = found, 1, #token, Paste.DraftKey()
        for index = 1, #shown do row(index) end
        paint()
        list:Show()
    end

    -- Moving to another thread leaves the list behind.
    function Picker.Sync()
        if owner ~= Paste.DraftKey() then Picker.Close() end
    end

    function Picker.Move(step)
        if not list:IsShown() then return end
        active = (active - 1 + step) % #shown + 1
        paint()
    end

    -- Puts a row's text in place of what was being typed. False when there's nothing to pick.
    function Picker.Accept(index)
        local item = list:IsShown() and shown[index or active]
        if not item then return false end
        local text = input:GetText()
        Picker.Close()
        -- /clear is done once picked: it arms the next message, and leaves no text.
        if item.fresh then
            input:SetText(text:sub(1, #text - tokenBytes))
            Paste.Arm(true)
            input:SetFocus()
            return true
        end
        -- Insert leaves the cursor after it; a SetText might not.
        input:SetText("")
        input:Insert(text:sub(1, #text - tokenBytes) .. (item.insert or item.text) .. " ")
        input:SetFocus()
        return true
    end

    -- An @machine goes out as T3 stores one: a link it reads for the chip, the machine's id
    -- in it. An @model goes out as the model:<instance>/<model> T3 reads.
    function Picker.Expand(text)
        local tags = {}
        for _, e in ipairs(machines()) do
            local label = e.name:gsub("%]", "")
            tags[#tags + 1] = { token = "@" .. e.name, reference = format("[%s](t3-context://v1/environment/environment_%s)", label, e.id) }
        end
        if selected then
            local _, list = Picker.ModelTokens(Selectors.ProvidersOn(selected.env), machineNames())
            for _, entry in ipairs(list) do
                -- A sentence goes on after a model's name: "ask @Claude Opus 5.5, then…".
                if entry.token ~= entry.reference then tags[#tags + 1] = { token = entry.token, reference = entry.reference, punctuated = true } end
            end
        end
        -- The longest first: "@AIQ Mac" isn't "@AIQ" followed by a word.
        table.sort(tags, function(a, b) return #a.token > #b.token end)
        for _, tag in ipairs(tags) do
            local token, reference, from = tag.token, tag.reference, 1
            while true do
                local first, last = text:find(token, from, true)
                if not first then break end
                local before = text:sub(math.max(1, first - 4), first - 1):match(chars .. "$") or ""
                local after = text:match(chars, last + 1) or ""
                local ends = boundary(after)
                    or (tag.punctuated and (after:find("[,;:!?%)]") or (after == "." and text:sub(last + 2, last + 2):find("^%s?$"))))
                if boundary(before) and ends then
                    text = text:sub(1, first - 1) .. reference .. text:sub(last + 1)
                    from = first + #reference
                else
                    from = last + 1
                end
            end
        end
        return text
    end

    input:SetScript("OnTabPressed", function() Picker.Accept() end)
    -- The arrow keys, seen as key presses: a box of several lines keeps them for its cursor
    -- and the game never fires OnArrowPressed on it.
    function Picker.Key(box, key)
        if not list:IsShown() then return end
        if key == "UP" or key == "DOWN" then
            Picker.Move(key == "DOWN" and 1 or -1)
            -- The cursor moved too: back to the end, where the list works.
            C_Timer.After(0, function() box:SetCursorPosition(#box:GetText()) end)
        elseif key == "LEFT" or key == "RIGHT" then
            Picker.Close()
        end
    end
end

input:SetScript("OnEnterPressed", function(self)
    if IsShiftKeyDown() then
        self:Insert("\n")
    elseif not UI.Picker.Accept() then
        sendCurrent()
    end
end)

-- ---------------------------------------------------------------- buttons and status

-- The footer starts with Settings (made with its panel, below) and then Refresh.
local refresh = UI.IconButton(frame, "refresh", "Refresh", "Ref", function() ns.Link.Send({ t = "refresh" }) end)
refresh:SetPoint("BOTTOMLEFT", 44, 10)
-- As in T3, beside the search box.
local newThread = UI.IconButton(frame, "compose", "New Thread", "New", function()
    local first = inbox and inbox.envs and inbox.envs[1]
    selected = { new = true, env = first and first.id or "" }
    UI.Quote.Clear()
    UI.History.pending = nil
    ns.Link.Send({ t = "open" })
    UI.Refresh()
    input:SetFocus()
end)
newThread:SetSize(26, 26)
newThread:SetPoint("LEFT", search, "RIGHT", 4, 0)
local reload = button(frame, "Reload UI", 100, function() ReloadUI() end)
reload:SetPoint("LEFT", refresh, "RIGHT", 6, 0)

-- Send and Stop share one place in the message box, next to the model, as in T3.
local send = button(inputBg, "Send", 64, sendCurrent, "primary")
send:SetHeight(24)
send:SetPoint("BOTTOMRIGHT", inputBg, "BOTTOMRIGHT", -8, 6)
function UI.Stop(force)
    if not selected or selected.new then return end
    if blockedReason("stop") then return UI.Notice(blockedReason("stop")) end
    local listed = selectedThread()
    if force and not (listed and listed.force) then return end
    local s = ns.Link.Send({ t = force and "forceStop" or "stop", e = selected.env, id = selected.id, run = force and listed.force or nil })
    stopping = { env = selected.env, id = selected.id, s = s, at = GetTime() }
    UI.Refresh()
end
local stop = button(inputBg, "Stop", 76, function() UI.Stop(false) end)
stop:SetHeight(24)
stop:SetPoint("BOTTOMRIGHT", inputBg, "BOTTOMRIGHT", -8, 6)
stop:Hide()
stop.force = button(inputBg, "Force Stop", 90, function() UI.Stop(true) end)
stop.force:SetHeight(24)
stop.force:SetPoint("RIGHT", stop, "LEFT", -6, 0)
stop.force:Hide()
stop.force:HookScript("OnEnter", function(self)
    Skin.Tooltip:SetOwner(self, "ANCHOR_TOP")
    Skin.Tooltip:AddLine("This run ignored Stop. Force Stop can kill its agent process.")
    Skin.Tooltip:Show()
end)
stop.force:HookScript("OnLeave", function() Skin.Tooltip:Hide() end)
-- An agent's question is answered from the same place.
askSend:SetParent(inputBg)
askSend:SetHeight(24)
askSend:ClearAllPoints()
askSend:SetPoint("BOTTOMRIGHT", inputBg, "BOTTOMRIGHT", -8, 6)

-- A run shows Stop, until there's something to send: then it's Send, which steers or queues.
function UI.ComposerButton()
    local listed = selectedThread()
    local isStopping = stopping ~= nil and selected ~= nil and stopping.env == selected.env and stopping.id == selected.id
    local writing = input:GetText():find("%S") ~= nil or #Paste.For(Paste.DraftKey()) > 0
    local answering = pendingAsk() ~= nil
    local showStop = ((listed ~= nil and UI.Stoppable(listed.s)) or isStopping) and not writing and not answering
    local showForce = showStop and not isStopping and listed.force ~= nil
    stop:SetShown(showStop)
    stop.force:SetShown(showForce)
    stop.force:SetEnabled(not blockedReason("stop"))
    send:SetShown(not showStop and not answering)
    Selectors.PlaceRow((answering and askSend) or (showStop and stop) or send, showForce and stop.force)
end

local statusLine = frame:CreateFontString(nil, "OVERLAY")
statusLine:SetFontObject(Skin.fonts.small)
statusLine:SetPoint("LEFT", reload, "RIGHT", 12, 0)
-- Level with the footer's buttons (10 up, 28 tall).
statusLine:SetPoint("RIGHT", frame, "BOTTOMRIGHT", -22, 24)
statusLine:SetJustifyH("LEFT")
statusLine:SetWordWrap(false)

-- The companion names the addon version on disk (inbox.av; older companions leave it out).
-- WoW reads addon files only when it starts, so a newer one there waits for a full
-- restart of WoW: /reload isn't enough. The version this addon was loaded as is read now.
local addonName = ...
local getMetadata = (C_AddOns and C_AddOns.GetAddOnMetadata) or GetAddOnMetadata
local LOADED_VERSION = getMetadata and getMetadata(addonName, "Version")
local restartSaid = false -- said in chat this UI session
-- The companion's suggestion to update T3 Code (inbox.t3u, when the T3 it talks to runs an
-- older one than the companion is made for; older companions leave it out), and the one
-- chat said this UI session. inbox.t3s says it in a few words, for the status pill (older
-- companions send only t3u).
local t3UpdateSaid
-- The pill's status in full, for its tooltip: the pill itself may say it in fewer words.
local statusInFull

-- A test build's label ("0.9.1-dev+57ee2ec") doesn't count here: it is 0.9.1.
local function versionNumbers(v)
    if type(v) ~= "string" then return nil end
    local core = v:match("^(%d+[%d%.]*)$") or v:match("^(%d+[%d%.]*)[-+]")
    if not core then return nil end
    local numbers = {}
    for n in core:gmatch("%d+") do numbers[#numbers + 1] = tonumber(n) end
    return numbers
end

-- What to say when the addon on disk is newer than this one, or another build of the same
-- version (the companion put its own build there), nil otherwise.
local function restartNote()
    local disk, loaded = versionNumbers(inbox and inbox.av), versionNumbers(LOADED_VERSION)
    if not disk or not loaded then return nil end
    local note = format("T3 WoW %s is installed: restart WoW to load it (/reload isn't enough)", inbox.av)
    for i = 1, math.max(#disk, #loaded) do
        local a, b = disk[i] or 0, loaded[i] or 0
        if a ~= b then
            return a > b and note or nil
        end
    end
    local labelled = inbox.av:find("[-+]") or LOADED_VERSION:find("[-+]")
    return labelled and inbox.av ~= LOADED_VERSION and note or nil
end

-- -1, 0 or 1 as version a (a list of numbers) is older than, the same as or newer than b.
function UI.CompareVersions(a, b)
    for i = 1, math.max(#a, #b) do
        local x, y = a[i] or 0, b[i] or 0
        if x ~= y then return x < y and -1 or 1 end
    end
    return 0
end

-- The companion names its own version (inbox.cv; older companions leave it out). The
-- addon and the companion are released together under one version (release.yml checks
-- they match), so the companion this addon was made for has the addon's version, and an
-- older one is out of date: CurseForge updated the addon, say, but not the companion.
-- What to say then (nil otherwise). An update written for an earlier UI session doesn't
-- count: one left in a slot may come from the companion that ran before an update. One
-- that doesn't name its session (0.4.1 and before) does, as for its ack (Link.lua).
-- The status pill says only "Update the T3 WoW companion"; the tooltip and chat say this.
-- UI.companionSaid: said in chat this UI session.
function UI.CompanionNote()
    local loaded = versionNumbers(LOADED_VERSION)
    if not loaded or not inbox or not ns.Link.IsMine(inbox) or (inbox.u ~= nil and inbox.u ~= ns.Link.Session()) then return nil end
    if inbox.cv == nil then
        return format("The T3 WoW companion is older than this addon (%s): %s", LOADED_VERSION, UI.Companion.update)
    end
    -- A test build's label (0.9.2-dev+57ee2ec) doesn't make it older: versionNumbers.
    local numbers = versionNumbers(inbox.cv)
    if not numbers or UI.CompareVersions(numbers, loaded) >= 0 then return nil end
    return format("T3 WoW companion %s is older than this addon (%s): %s", inbox.cv, LOADED_VERSION, UI.Companion.update)
end

-- The pill's tooltip: its status in full (the pill can cut it short), then the rest worth
-- knowing about the link, one short line each.
function UI.StatusLines()
    local lines = { statusInFull or connection:GetText() }
    local link = ns.Link.Status()
    local used, total = ns.Link.SlotsUsed()
    local left = total - used
    lines[#lines + 1] = format("%s%d of %d updates left this UI session%s", left == 0 and "|cffff8000" or (ns.Link.SlotsLow() and "|cffffd100" or ""),
        left, total, ns.Link.SlotsLow() and ": Reload UI gives back all of them|r" or "")
    if link.inboxAge then
        local age = math.floor(link.inboxAge)
        lines[#lines + 1] = "Last update " .. (age < 60 and format("%ds", age) or format("%dm", math.floor(age / 60))) .. " ago"
            .. (link.signals == "off" and ", on a timer: font signals don't work in this game client" or "")
    else
        lines[#lines + 1] = "No update from the companion yet"
    end
    local versions = "Addon " .. (LOADED_VERSION or "?")
    if inbox then versions = versions .. ", companion " .. (type(inbox.cv) == "string" and inbox.cv or "older (it doesn't say)") end
    lines[#lines + 1] = versions
    -- The T3 Code update, when another note has the pill.
    if inbox and type(inbox.t3u) == "string" and not lines[1]:find(inbox.t3u, 1, true) then
        lines[#lines + 1] = "|cffffd100" .. inbox.t3u .. "|r"
    end
    if UI.CompanionNote() then
        lines[#lines + 1] = UI.Companion.howToUpdate
    end
    if connectionPill.hit.reloads then lines[#lines + 1] = "Click to Reload UI" end
    return lines
end

local function renderStatus()
    local link = ns.Link.Status()
    local connected, full
    if ns.Link.Exhausted() then
        connected = "|cffff8000All 200 updates of this session used: Reload UI|r"
    elseif link.loadError then
        connected = "|cffff4040Slot addons blocked (" .. tostring(link.loadError) .. "): enable T3 WoW slots in AddOns at character select|r"
    elseif ns.Link.Stalled() and inbox and type(inbox.unr) == "string" then
        -- The companion runs and sees the strip, but it doesn't read (inbox.unr says why).
        connected = "|cffff4040Companion can't read the game's strip (" .. inbox.unr .. ")|r"
        full = "|cffff4040The T3 WoW companion runs and sees the game's strip, but can't read it (" .. inbox.unr .. "): commands from the game don't reach it|r"
    elseif ns.Link.Stalled() then
        connected = "|cffff4040" .. UI.Companion.stalled .. "|r"
    elseif not inbox then
        connected = "|cffa0a0a0Waiting for the companion…|r"
    elseif inbox.auth then
        connected = "|cffff4040" .. inbox.auth .. "|r"
    elseif restartNote() then
        connected = "|cffff8000" .. restartNote() .. "|r"
    elseif UI.CompanionNote() then
        -- In a few words: the note's sentence goes to the tooltip and chat.
        connected = "|cffff8000Update the T3 WoW companion|r"
        full = "|cffff8000" .. UI.CompanionNote() .. "|r"
    elseif inbox.uns then
        connected = "|cffff8000Restart WoW to send from the game|r"
        full = "|cffff8000" .. blockedReason("send") .. "|r"
    elseif ns.Link.SlotsLow() then
        connected = format("|cffffd100%d/%d updates used: Reload UI soon|r", ns.Link.SlotsUsed())
    elseif type(inbox.t3u) == "string" then
        connected = "|cffffd100" .. (type(inbox.t3s) == "string" and inbox.t3s or inbox.t3u) .. "|r"
        full = "|cffffd100" .. inbox.t3u .. "|r"
    elseif inbox.trust and TRUST_NAME[inbox.trust] then
        connected = "|cff40c040Connected|r |cffa0a0a0(" .. format(UI.Companion.trust, TRUST_NAME[inbox.trust]) .. ")|r"
    else
        connected = "|cff40c040Connected|r"
    end
    statusInFull = full or connected
    connection:SetWidth(0)
    connection:SetText(connected)
    -- The pill fits the text, up to the room the title bar has; the dot takes its color.
    local room = math.max(120, frame:GetWidth() - (title:GetStringWidth() or 60) - 170)
    local width = math.min(room, math.ceil(connection:GetStringWidth() or 0) + 1)
    connection:SetWidth(width)
    connectionPill.proxy:SetWidth(width + 30)
    local dot = connected:match("^|cff(%x%x%x%x%x%x)")
    connectionDot:SetColors(dot and { hexColor(dot) } or "dim")
    local showReload = (ns.Link.Exhausted() or ns.Link.SlotsLow() or link.loadError ~= nil) and true or false
    reload:SetShown(showReload)
    statusLine:SetPoint("LEFT", showReload and reload or refresh, "RIGHT", 8, 0)
    connectionPill.hit.reloads = connected:find("Reload UI", 1, true) ~= nil
    local line = notice
    if not line and inbox and inbox.notes and #inbox.notes > 0 then
        local last = inbox.notes[#inbox.notes]
        if time() - last.at < 30 then line = last.x end
    end
    if link.queue > 0 then line = "Sending…" end
    statusLine:SetText(line or "")
    local listed = selectedThread()
    local isStopping = stopping ~= nil and selected ~= nil and stopping.env == selected.env and stopping.id == selected.id
    stop:SetText(isStopping and "Stopping…" or "Stop")
    stop:SetEnabled(not isStopping and listed ~= nil and UI.Stoppable(listed.s) and not blockedReason("stop"))
    UI.ComposerButton()
    send:SetText((selected and selected.new and "Start") or "Send")
    send:SetEnabled(selected ~= nil and not blockedReason((selected.new and "new") or "send"))
    setPlaceholder()
end

-- ---------------------------------------------------------------- settings

local DEFAULTS = {
    toasts = true, chat = true, sound = true, duration = 8, maxToasts = 4, approvalOpensT3 = false,
    onCompleted = true, onWaiting = true, onFailed = true, onStopped = false,
    -- Fading the window while you move or fight: off until you pick Dim or Hide.
    fade = "off", fadeMoving = true, fadeCombat = true,
}
local EVENT_SETTING = {
    completed = "onCompleted", idle = "onCompleted", rolled_back = "onCompleted",
    waiting = "onWaiting", action = "onWaiting", approval = "onWaiting", card = "onWaiting", failed = "onFailed", interrupted = "onStopped", cancelled = "onStopped",
}
local DURATIONS = { 5, 8, 15, 30, 0 } -- 0: until clicked

local function settings()
    T3WoWDB = T3WoWDB or {}
    local s = T3WoWDB.settings or {}
    T3WoWDB.settings = s
    for key, value in pairs(DEFAULTS) do
        if s[key] == nil then s[key] = value end
    end
    return s
end

local selectThread -- defined with the API below

-- The threads opened since the UI loaded, which the mouse's side buttons step through as
-- they do in T3. Works like a browser's history, except that New Thread isn't a stop.
-- On UI, not a local of its own: the file has all of Lua's 200 locals in one chunk.
UI.History = { list = {}, at = 0 }

function UI.History.Visit(envId, threadId, ro)
    UI.History.pending = nil -- a thread opened any other way wins over presses still waiting
    local here = UI.History.list[UI.History.at]
    if here and here.env == envId and here.id == threadId then return end
    for i = #UI.History.list, UI.History.at + 1, -1 do UI.History.list[i] = nil end
    UI.History.at = UI.History.at + 1
    UI.History.list[UI.History.at] = { env = envId, id = threadId, ro = ro }
end

-- Quick presses add up: only the thread they end on is opened, once they stop, so the
-- companion isn't asked for each one on the way.
function UI.History.Step(step)
    -- From the composer, Back is the thread you left for it, which is still the current stop.
    local pending = UI.History.pending
    local leaving = step < 0 and composing() and not pending
    local to = (pending and pending.to or UI.History.at) + (leaving and 0 or step)
    if not UI.History.list[to] then return end
    UI.History.pending = { to = to, due = GetTime() + 0.25 }
end

-- Every frame: opens the thread the presses ended on, once they've stopped.
function UI.History.Land()
    local pending = UI.History.pending
    if not pending or GetTime() < pending.due then return end
    UI.History.at, UI.History.pending = pending.to, nil
    local stop = UI.History.list[pending.to]
    if selected and not selected.new and selected.env == stop.env and selected.id == stop.id then return end
    selectThread(stop.env, stop.id, stop.ro) -- its Visit finds this is already the current stop
end

function UI.OpenThread(threadId, envId, ro)
    frame:Show()
    selectThread(envId or "", threadId, ro)
end

-- ---------------------------------------------------------------- notifications

local TOAST_WIDTH, TOAST_HEIGHT, TOAST_GAP, TOAST_LIMIT = 320, 60, 6, 10
-- A notification's icon: a circle in the status color with a check, a cross or a "?".
local STATUS_ICON = {
    completed = "check", idle = "check", rolled_back = "check", waiting = "?", action = "?", approval = "?", card = "?",
    failed = "close", interrupted = "close", cancelled = "close",
}

-- Notifications stack down from this anchor; "Move notifications" in settings shows it.
-- It has a notification's exact size and place, so where you drop it is where the first
-- notification appears.
local toastAnchor = CreateFrame("Frame", "T3WoWToastAnchor", UIParent)
toastAnchor:SetSize(TOAST_WIDTH, TOAST_HEIGHT)
toastAnchor:SetFrameStrata("DIALOG")
toastAnchor:SetClampedToScreen(true)
toastAnchor:SetMovable(true)
toastAnchor:RegisterForDrag("LeftButton")
Skin.Box(toastAnchor, { shape = "panel", fill = "card", ring = "accent" })
toastAnchor:SetAlpha(0)
toastAnchor:EnableMouse(false)
local anchorTitle = toastAnchor:CreateFontString(nil, "OVERLAY")
anchorTitle:SetFontObject(Skin.fonts.strong)
anchorTitle:SetPoint("CENTER", 0, 8)
anchorTitle:SetText("T3 WoW notifications appear here")
local anchorHint = toastAnchor:CreateFontString(nil, "OVERLAY")
anchorHint:SetFontObject(Skin.fonts.small)
anchorHint:SetPoint("CENTER", 0, -9)
anchorHint:SetText("Drag to move, then click Done moving")
toastAnchor:SetScript("OnDragStart", toastAnchor.StartMoving)
toastAnchor:SetScript("OnDragStop", function(self)
    self:StopMovingOrSizing()
    local point, _, relativePoint, x, y = self:GetPoint()
    settings().toastPoint = { point, relativePoint, x, y }
end)

local function placeAnchor()
    local p = settings().toastPoint
    toastAnchor:ClearAllPoints()
    if p then
        toastAnchor:SetPoint(p[1], UIParent, p[2], p[3], p[4])
    else
        toastAnchor:SetPoint("TOP", UIParent, "TOP", 0, -150)
    end
end

local toasts, toastPool = {}, {}

-- The waits you've been told about, kept across /reload (machine id by "machine:thread").
-- A notification counts once it ran its time or was clicked: one a reload wiped, one
-- pushed off by newer ones or one never shown doesn't.
-- On UI, not a local of its own: the file has all of Lua's 200 locals in one chunk.
UI.Waits = { caughtUp = {} }
function UI.Waits.Seen()
    T3WoWDB = T3WoWDB or {}
    T3WoWDB.seenWaiting = T3WoWDB.seenWaiting or {}
    return T3WoWDB.seenWaiting
end
function UI.Waits.Key(envId, threadId) return tostring(envId) .. ":" .. tostring(threadId) end
function UI.Waits.NeedsYou(status) return EVENT_SETTING[status] == "onWaiting" end
function UI.Waits.MarkSeen(toast)
    if toast.waitKey then UI.Waits.Seen()[toast.waitKey] = toast.envId end
end
function UI.Waits.Reading(envId, threadId)
    return frame:IsShown() and selected and selected.id == threadId and selected.env == envId
end

local function layoutToasts()
    for index, toast in ipairs(toasts) do
        toast:ClearAllPoints()
        toast:SetPoint("TOP", toastAnchor, "TOP", 0, -(index - 1) * (TOAST_HEIGHT + TOAST_GAP))
    end
end

local function removeToast(toast)
    for index, other in ipairs(toasts) do
        if other == toast then
            table.remove(toasts, index)
            break
        end
    end
    toast:SetScript("OnUpdate", nil)
    toast:Hide()
    toastPool[#toastPool + 1] = toast
    layoutToasts()
end

local function trimToasts()
    local limit = math.max(1, math.min(TOAST_LIMIT, tonumber(settings().maxToasts) or 4))
    while #toasts > limit do removeToast(toasts[#toasts]) end
end

local function newToast()
    local toast = table.remove(toastPool)
    if toast then return toast end
    toast = CreateFrame("Button", nil, UIParent)
    toast:SetSize(TOAST_WIDTH, TOAST_HEIGHT)
    toast:SetFrameStrata("DIALOG")
    toast.box = Skin.Box(toast, { shape = "panel", fill = "card", ring = "border" })
    toast.circle = Skin.Box(toast, { shape = "pill", fill = "raised", height = 28, free = true, layer = "ARTWORK" })
    toast.circle:SetPoint("LEFT", toast, "LEFT", 14, 0)
    toast.circle.proxy:SetSize(28, 28)
    toast.icon = Skin.Glyph(toast, "check", 18, "text", "OVERLAY")
    toast.icon:SetPoint("CENTER", toast.circle.proxy, "CENTER")
    toast.mark = toast:CreateFontString(nil, "OVERLAY")
    toast.mark:SetFontObject(Skin.fonts.title)
    toast.mark:SetPoint("CENTER", toast.circle.proxy, "CENTER", 0, 0)
    toast.mark:SetText("?")
    toast.head = toast:CreateFontString(nil, "OVERLAY")
    toast.head:SetFontObject(Skin.fonts.small)
    toast.head:SetPoint("TOPLEFT", toast.circle.proxy, "TOPRIGHT", 12, 3)
    toast.head:SetPoint("RIGHT", -12, 0)
    toast.head:SetJustifyH("LEFT")
    toast.title = toast:CreateFontString(nil, "OVERLAY")
    toast.title:SetFontObject(Skin.fonts.strong)
    toast.title:SetPoint("TOPLEFT", toast.head, "BOTTOMLEFT", 0, -3)
    toast.title:SetPoint("RIGHT", -12, 0)
    toast.title:SetJustifyH("LEFT")
    toast.title:SetWordWrap(false)
    toast.sub = toast:CreateFontString(nil, "OVERLAY")
    toast.sub:SetFontObject(Skin.fonts.small)
    toast.sub:SetPoint("TOPLEFT", toast.title, "BOTTOMLEFT", 0, -3)
    toast.sub:SetPoint("RIGHT", -12, 0)
    toast.sub:SetJustifyH("LEFT")
    toast:EnableMouse(true)
    toast:RegisterForClicks("LeftButtonUp", "RightButtonUp")
    toast:SetScript("OnClick", function(self, mouse)
        -- Left-click opens the thread in the T3 WoW window (an approval or a card, with the
        -- setting on: in T3, the only place it can be answered); right-click only dismisses.
        local threadId, envId, inT3 = self.threadId, self.envId, self.inT3
        UI.Waits.MarkSeen(self)
        removeToast(self)
        if mouse == "LeftButton" and threadId then
            if inT3 then openInT3(threadId, envId) else UI.OpenThread(threadId, envId) end
        end
    end)
    toast:SetScript("OnEnter", function(self) self.hovered = true end)
    toast:SetScript("OnLeave", function(self) self.hovered = false end)
    return toast
end

local function toastUpdate(self)
    local now = GetTime()
    local shown = now - self.shownAt
    if shown < 0.2 then return self:SetAlpha(shown / 0.2) end
    if self.duration == 0 then return self:SetAlpha(1) end -- "until clicked" never fades
    if self.hovered then
        -- Hovering holds it on screen.
        self.shownAt = math.max(self.shownAt, now - self.duration)
        return self:SetAlpha(1)
    end
    local fading = shown - self.duration
    if fading <= 0 then return self:SetAlpha(1) end
    if fading >= 0.6 then
        UI.Waits.MarkSeen(self)
        return removeToast(self)
    end
    self:SetAlpha(1 - fading / 0.6)
end

local function showToast(event)
    placeAnchor()
    local s = STATUS[event.s] or { event.s or "Done", "ffffff" }
    local toast = newToast()
    local machineIndex = envIndexById(event.e)
    local machine = machineIndex and env(machineIndex)
    -- One notification per thread: a newer one replaces it.
    for _, other in ipairs(toasts) do
        if event.id and other.threadId == event.id and other.envId == event.e then
            removeToast(other)
            break
        end
    end
    toast.threadId, toast.envId, toast.inT3 = event.id, event.e, (event.s == "approval" or event.s == "card") and settings().approvalOpensT3 == true
    toast.waitKey = event.id and UI.Waits.NeedsYou(event.s) and UI.Waits.Key(event.e, event.id) or nil
    local icon = STATUS_ICON[event.s] or "check"
    local r, g, b = hexColor(s[2])
    toast.circle:SetColors({ r, g, b, 0.18 })
    toast.icon:SetTexture("Interface\\AddOns\\T3WoW\\Media\\" .. (icon == "?" and "check" or icon))
    Skin.SetGlyphColor(toast.icon, { r, g, b })
    toast.icon:SetShown(icon ~= "?")
    toast.mark:SetTextColor(r, g, b)
    toast.mark:SetShown(icon == "?")
    toast.head:SetText(format("T3 WoW · |cff%s%s|r", s[2], s.notice or s[1]))
    toast.title:SetText(event.t ~= "" and event.t or "Thread")
    toast.sub:SetText((machine and machine.name or "") .. (event.id and (toast.inT3 and "  ·  click to open in T3" or "  ·  click to open") or ""))
    -- Classic outlines a notification in its status color, as the game's own alerts do.
    toast.box:SetColors(nil, Skin.ThemeKey() == "classic" and { r, g, b, 1 } or "border")
    toast.duration = settings().duration
    toast.shownAt = GetTime()
    toast.hovered = false
    table.insert(toasts, 1, toast)
    -- At most the number set in Settings: the oldest goes first.
    trimToasts()
    layoutToasts()
    toast:SetAlpha(0)
    toast:SetScript("OnUpdate", toastUpdate)
    toast:Show()
end

-- T3 Code's own two sounds (Media\notification-*.mp3, see Media\Sounds.txt), so a
-- notification sounds like the app and not like a whisper: one for a thread that needs you,
-- one for the rest. The game only finds a file added while it ran after a restart; until
-- then the whisper sound stands in.
local SOUND = "Interface\\AddOns\\T3WoW\\Media\\notification-%s.mp3"
local function playSound(status)
    local which = EVENT_SETTING[status] == "onWaiting" and "input" or "completion"
    if PlaySoundFile and PlaySoundFile(format(SOUND, which), "SFX") then return end
    if SOUNDKIT and SOUNDKIT.TELL_MESSAGE then PlaySound(SOUNDKIT.TELL_MESSAGE) end
end

-- Returns what happened, for /t3 status.
function UI.Alert(event)
    local s = settings()
    -- Nothing to announce about the thread you're reading.
    if UI.Waits.Reading(event.e, event.id) then
        return "not shown: you were reading that thread"
    end
    if not s[EVENT_SETTING[event.s] or "onCompleted"] then return "not shown: turned off in Settings" end
    local status = STATUS[event.s] or { event.s, "ffffff" }
    if s.chat then
        print(format("|cff8f8fffT3|r %s: |cff%s%s|r", event.t ~= "" and event.t or "Thread", status[2], status.notice or status[1]))
    end
    if s.sound then playSound(event.s) end
    if s.toasts then showToast(event) end
    return s.toasts and "shown" or "chat line only (notifications off in Settings)"
end

-- ---------------------------------------------------------------- settings panel

local refreshThemeControls -- set with the settings panel's controls
local settingsPanel = CreateFrame("Frame", "T3WoWSettings", frame)
settingsPanel:SetSize(SIZE.settings, 560)
settingsPanel:SetPoint("TOPLEFT", frame, "TOPRIGHT", 6, 0)
Skin.Box(settingsPanel, { shape = "panel", fill = "bg", ring = "border", ringLayer = "BORDER", sub = -8 })
settingsPanel:EnableMouse(true)
settingsPanel:Hide()

-- ---------------------------------------------------------------- fading while you play

-- In Settings, the window can dim or go invisible while you move or are in combat, and come
-- back when you stop or leave combat. Only its alpha changes: Show and Hide would tell the
-- companion the window closed and lose what Escape and the popups expect, and SetAlpha is
-- allowed in combat. It stays whole while you point at it, type in it (the message box or
-- the search box keep their text and the cursor) or have one of its popups open, and when
-- you open it while moving or fighting it waits for you to stop before it fades. A flight
-- path doesn't count as moving.
UI.Fade = {
    MODES = { "off", "dim", "hide" },
    NAMES = { off = "Off", dim = "Dim", hide = "Hide" },
    LEVEL = { dim = 0.35, hide = 0 }, -- the window's alpha while faded
    OUT = 0.4, IN = 0.15, -- seconds to fade out, and to come back
    POPUPS = { "T3WoWDropdownList", "T3WoWPictureZoom", "T3WoWPermissions" }, -- on UIParent, not the window
    alpha = 1,
    held = false, -- opened while moving or fighting: no fading until that stops
}

-- In combat the game keeps your speed secret, and comparing a secret value is an error: then
-- it counts as standing still, and In combat decides.
function UI.Fade.Moving()
    if UnitOnTaxi and UnitOnTaxi("player") then return false end
    if not GetUnitSpeed then return false end
    local speed = GetUnitSpeed("player")
    if issecretvalue and issecretvalue(speed) then return false end
    return (speed or 0) > 0
end

function UI.Fade.InCombat()
    if InCombatLockdown and InCombatLockdown() then return true end
    return UnitAffectingCombat ~= nil and UnitAffectingCombat("player") and true or false
end

-- Whether the setting says to fade right now: you're doing something it's on for.
function UI.Fade.Busy()
    local s = settings()
    if s.fade ~= "dim" and s.fade ~= "hide" then return false end
    return (s.fadeMoving and UI.Fade.Moving()) or (s.fadeCombat and UI.Fade.InCombat()) or false
end

-- The alpha the window is heading for.
function UI.Fade.Target()
    if not UI.Fade.Busy() then
        UI.Fade.held = false
        return 1
    end
    if UI.Fade.held then return 1 end
    if input:HasFocus() or (search and search:HasFocus()) then return 1 end
    if frame:IsMouseOver() or (settingsPanel:IsShown() and settingsPanel:IsMouseOver()) then return 1 end
    -- An open dropdown list, picture or permissions popup: you're using the window.
    for _, name in ipairs(UI.Fade.POPUPS) do
        if _G[name] and _G[name]:IsShown() then return 1 end
    end
    return UI.Fade.LEVEL[settings().fade]
end

-- Every frame while the window shows: a step toward the target alpha.
function UI.Fade.Step(delta)
    local target, alpha = UI.Fade.Target(), UI.Fade.alpha
    if alpha == target then return end
    if alpha < target then
        alpha = math.min(target, alpha + delta / UI.Fade.IN)
    else
        alpha = math.max(target, alpha - delta / UI.Fade.OUT)
    end
    UI.Fade.alpha = alpha
    frame:SetAlpha(alpha)
end

-- Opening the window shows it whole, even mid-fight.
function UI.Fade.Opened()
    UI.Fade.alpha, UI.Fade.held = 1, UI.Fade.Busy()
    frame:SetAlpha(1)
end

do
    local settingsTitle = settingsPanel:CreateFontString(nil, "OVERLAY")
    settingsTitle:SetFontObject(Skin.fonts.title)
    settingsTitle:SetPoint("LEFT", settingsPanel, "TOPLEFT", 16, -SIZE.title / 2)
    settingsTitle:SetText("Settings")
    local settingsClose = Skin.CloseButton(settingsPanel, function() settingsPanel:Hide() end)
    settingsClose:SetPoint("TOPRIGHT", -8, -8)
    local settingsLine = Skin.Line(settingsPanel)
    settingsLine:SetPoint("TOPLEFT", 1, -SIZE.title)
    settingsLine:SetPoint("TOPRIGHT", -1, -SIZE.title)

    local checks = {}
    local layoutY = -SIZE.title - 12

    local function sectionLabel(text)
        local label = settingsPanel:CreateFontString(nil, "OVERLAY")
        label:SetFontObject(Skin.fonts.label)
        label:SetPoint("TOPLEFT", 16, layoutY)
        label:SetText(text)
        layoutY = layoutY - 22
    end

    -- get/set default to the settings table entry named key.
    local function checkbox(text, key, get, set)
        local check = Skin.Check(settingsPanel)
        check:SetPoint("TOPLEFT", 16, layoutY)
        local label = settingsPanel:CreateFontString(nil, "OVERLAY")
        label:SetFontObject(Skin.fonts.text)
        label:SetPoint("LEFT", check, "RIGHT", 8, 0)
        label:SetText(text)
        check.label = label
        check.get = get or function() return settings()[key] end
        check.set = set or function(value) settings()[key] = value end
        check:SetScript("OnClick", function(self)
            self.set(self:GetChecked() and true or false)
            Skin.UpdateCheck(self)
        end)
        checks[#checks + 1] = check
        layoutY = layoutY - 26
        return check
    end

    -- A label on the left of a row, its control at SIZE.field.
    local function fieldLabel(text)
        local label = settingsPanel:CreateFontString(nil, "OVERLAY")
        label:SetFontObject(Skin.fonts.text)
        label:SetPoint("TOPLEFT", 16, layoutY - 7)
        label:SetText(text)
        return label
    end

    -- Greys a dropdown out (and back).
    local function setDropdownEnabled(dd, on)
        dd:SetEnabled(on)
        dd:SetAlpha(on and 1 or 0.5)
    end

    local function placeDropdown(dd)
        dd:SetPoint("TOPLEFT", settingsPanel, "TOPLEFT", SIZE.field, layoutY - 2)
    end

    local function durationName(d)
        return d == 0 and "Until clicked" or (d .. " seconds")
    end

    local refreshToastControls -- set below, once the controls exist

    -- The look: the theme, and how tightly the thread list is packed. Both apply at once.
    sectionLabel("Appearance")
    fieldLabel("Theme")
    local themeMenu = dropdown(settingsPanel, "T3WoWThemeMenu", 150, {
        entries = function()
            local list = {}
            for _, key in ipairs(Skin.ORDER) do
                local name = Skin.THEMES[key].name
                if key == "flat" and type(ElvUI) == "table" then name = name .. " (ElvUI colors)" end
                list[#list + 1] = { text = name, value = key }
            end
            return list
        end,
        isSelected = function(key) return Skin.ThemeKey() == key end,
        pick = function(key) Skin.Set(key) end,
    })
    placeDropdown(themeMenu)
    layoutY = layoutY - 34
    checkbox("Compact thread list", "compact", nil, function(value)
        settings().compact = value
        UI.Refresh()
    end)

    -- Fading the window while you move or fight (UI.Fade, below): Off, Dim or Hide, and when.
    fieldLabel("Fade window")
    -- On UI.Fade, not locals: this block already holds nearly all of the chunk's 200.
    UI.Fade.menu = dropdown(settingsPanel, "T3WoWFadeMenu", 150, {
        entries = function()
            local list = {}
            for _, mode in ipairs(UI.Fade.MODES) do list[#list + 1] = { text = UI.Fade.NAMES[mode], value = mode } end
            return list
        end,
        isSelected = function(mode)
            local saved = T3WoWDB and T3WoWDB.settings
            return (saved and saved.fade or "off") == mode
        end,
        pick = function(mode)
            settings().fade = mode
            UI.Fade.RefreshControls()
        end,
    })
    placeDropdown(UI.Fade.menu)
    layoutY = layoutY - 34
    UI.Fade.checks = { checkbox("While moving", "fadeMoving"), checkbox("In combat", "fadeCombat") }
    -- Moving and combat only matter once the window fades.
    function UI.Fade.RefreshControls()
        local mode = settings().fade
        UI.Fade.menu:SetLabel(UI.Fade.NAMES[mode] or UI.Fade.NAMES.off)
        local on = mode == "dim" or mode == "hide"
        for _, check in ipairs(UI.Fade.checks) do
            check:SetEnabled(on)
            check:SetAlpha(on and 1 or 0.4)
            check.label:SetAlpha(on and 1 or 0.5)
        end
    end
    layoutY = layoutY - 8

    sectionLabel("Notifications")
    checkbox("Line in chat", "chat")
    checkbox("Sound", "sound")
    -- Last, right above the options it switches on and off.
    checkbox("On-screen notification", "toasts", nil, function(value)
        settings().toasts = value
        refreshToastControls()
    end)

    -- How long notifications stay: a dropdown.
    local durationLabel = fieldLabel("Stay on screen")
    local durationMenu = dropdown(settingsPanel, "T3WoWDurationMenu", 150, {
        entries = function()
            local list = {}
            for _, d in ipairs(DURATIONS) do list[#list + 1] = { text = durationName(d), value = d } end
            return list
        end,
        -- Asked while the addon loads too, before saved settings exist: read them without
        -- creating anything.
        isSelected = function(d)
            local saved = T3WoWDB and T3WoWDB.settings
            return saved ~= nil and saved.duration == d
        end,
        pick = function(d)
            settings().duration = d
            refreshToastControls()
        end,
    })
    placeDropdown(durationMenu)
    layoutY = layoutY - 34

    -- How many stay on screen at once: a slider, 1 to 10. The oldest makes room.
    local maxLabel = fieldLabel("At most")
    local maxSlider = CreateFrame("Slider", "T3WoWMaxToasts", settingsPanel)
    maxSlider:SetOrientation("HORIZONTAL")
    maxSlider:SetSize(70, 16)
    maxSlider:SetPoint("TOPLEFT", settingsPanel, "TOPLEFT", SIZE.field + 4, layoutY - 6)
    maxSlider:SetMinMaxValues(1, TOAST_LIMIT)
    maxSlider:SetValueStep(1)
    if maxSlider.SetObeyStepOnDrag then maxSlider:SetObeyStepOnDrag(true) end
    maxSlider:EnableMouseWheel(true)
    Skin.Slider(maxSlider)
    local maxValue = settingsPanel:CreateFontString(nil, "OVERLAY")
    maxValue:SetFontObject(Skin.fonts.small)
    maxValue:SetPoint("LEFT", maxSlider, "RIGHT", 10, 0)
    local function maxName(n) return n .. " at a time" end
    maxSlider:SetScript("OnValueChanged", function(self, value)
        local n = math.floor(value + 0.5)
        maxValue:SetText(maxName(n))
        Skin.UpdateSlider(self)
        if settings().maxToasts ~= n then
            settings().maxToasts = n
            trimToasts()
        end
    end)
    maxSlider:SetScript("OnMouseWheel", function(self, delta) self:SetValue(self:GetValue() + delta) end)
    layoutY = layoutY - 32

    local moveButton = button(settingsPanel, "Move notifications", (SIZE.settings - 38) / 2, nil)
    moveButton:SetPoint("TOPLEFT", 16, layoutY)
    local testButton = button(settingsPanel, "Test", (SIZE.settings - 38) / 2, function()
        -- Uses your most recent thread, so clicking the sample opens a real thread too.
        local latest = inbox and inbox.threads and inbox.threads[1]
        local latestEnv = latest and env(latest.e)
        showToast({
            s = "completed",
            t = latest and ("Test: " .. latest.t) or "Test notification",
            id = latest and latest.id,
            e = latestEnv and latestEnv.id,
        })
    end)
    testButton:SetPoint("LEFT", moveButton, "RIGHT", 6, 0)
    layoutY = layoutY - 42

    local function setAnchorUnlocked(unlocked)
        placeAnchor()
        toastAnchor:SetAlpha(unlocked and 1 or 0)
        toastAnchor:EnableMouse(unlocked)
        moveButton:SetText(unlocked and "Done moving" or "Move notifications")
    end
    moveButton:SetScript("OnClick", function() setAnchorUnlocked(toastAnchor:GetAlpha() == 0) end)

    -- The duration, moving and testing only matter for on-screen notifications.
    refreshToastControls = function()
        local on = settings().toasts and true or false
        durationMenu:SetLabel(durationName(settings().duration))
        maxSlider:SetValue(settings().maxToasts)
        maxValue:SetText(maxName(settings().maxToasts))
        Skin.UpdateSlider(maxSlider)
        maxSlider:EnableMouse(on)
        maxSlider:EnableMouseWheel(on)
        maxSlider:SetAlpha(on and 1 or 0.4)
        maxLabel:SetAlpha(on and 1 or 0.5)
        maxValue:SetAlpha(on and 1 or 0.5)
        durationLabel:SetAlpha(on and 1 or 0.5)
        setDropdownEnabled(durationMenu, on)
        if not on then setAnchorUnlocked(false) end
        moveButton:SetEnabled(on)
        testButton:SetEnabled(on)
    end

    sectionLabel("Notify when a thread")
    checkbox("Finishes", "onCompleted")
    checkbox("Needs you", "onWaiting")
    checkbox("Fails", "onFailed")
    checkbox("Is stopped", "onStopped")
    -- Off by default: a stray click mid-fight shouldn't pull you out of the game. Off, an
    -- approval's notification opens the thread here, and its Open in T3 button goes on.
    -- It goes for a card only T3 can answer (a secret, a machine link) too.
    checkbox("Clicking an approval opens T3", "approvalOpensT3")
    layoutY = layoutY - 8

    sectionLabel("Minimap")
    checkbox("Show minimap button", nil,
        function() return not (T3WoWDB and T3WoWDB.minimap and T3WoWDB.minimap.hide) end,
        function(value) if ns.Minimap and ns.Minimap.Show then ns.Minimap.Show(value) end end)
    settingsPanel:SetHeight(-layoutY + 10)

    refreshThemeControls = function()
        themeMenu:SetLabel(Skin.Theme().name)
    end

    settingsPanel:SetScript("OnShow", function()
        for _, check in ipairs(checks) do
            check:SetChecked(check.get() and true or false)
            Skin.UpdateCheck(check)
        end
        refreshThemeControls()
        refreshToastControls()
        UI.Fade.RefreshControls()
    end)
    settingsPanel:SetScript("OnHide", function() setAnchorUnlocked(false) end)

    local settingsButton = UI.IconButton(frame, "gear", "Settings", "Set", function() settingsPanel:SetShown(not settingsPanel:IsShown()) end)
    settingsButton:SetPoint("BOTTOMLEFT", 12, 10)
end

function UI.ShowSettings()
    frame:Show()
    settingsPanel:Show()
end

-- ---------------------------------------------------------------- API used by Link

-- viewAsIs: an update that left the conversation as drawn (drawnAsIs).
function UI.Refresh(viewAsIs)
    if not frame:IsShown() then return end
    renderList()
    if not viewAsIs then renderView() end
    Paste.Render()
    Selectors.Render()
    UI.Picker.Sync()
    renderStatus()
end

-- The first update of a UI session says in chat that the companion reached the game.
local announced = false
local function announce(data)
    if announced then return end
    announced = true
    local tag = "|cff8f8fffT3 WoW|r"
    if data.auth then
        print(tag .. " companion connected. |cffff4040" .. tostring(data.auth) .. "|r")
        return
    end
    local waiting = 0
    for _, t in ipairs(data.threads or {}) do
        if (t.s == "waiting" or t.s == "action") and not t.set then waiting = waiting + 1 end
    end
    print(tag .. " connected to T3." .. (waiting > 0 and format(" |cffff8000%d %s you.|r", waiting, waiting == 1 and "thread needs" or "threads need") or ""))
end

-- Alerts come from a thread changing status, so a thread already waiting when the UI
-- session starts gets none. The first update that lists a machine's threads in this
-- session shows a notification, without a sound, for each wait you haven't been told
-- about. Only this session's updates: one left in a slot can be out of date.
function UI.Waits.CatchUp(data)
    if not ns.Link.IsCurrent(data) then return end
    local s = settings()
    local seen = UI.Waits.Seen()
    local threads = data.threads or {}
    local listed, waiting = {}, {}
    for _, t in ipairs(threads) do
        local envId = envIdOf(t.e)
        if envId then
            listed[envId] = true
            if UI.Waits.NeedsYou(t.s) then waiting[UI.Waits.Key(envId, t.id)] = true end
        end
    end
    -- A wait that's over is forgotten, so the thread's next one notifies.
    for key, envId in pairs(seen) do
        if listed[envId] and not waiting[key] then seen[key] = nil end
    end
    for _, toast in ipairs(toasts) do
        if listed[toast.envId] and not waiting[toast.waitKey] then toast.waitKey = nil end
    end
    if s.toasts and s.onWaiting then
        -- From the end of the list: the newest are shown last, so they stay if there are too many.
        for index = #threads, 1, -1 do
            local t = threads[index]
            local envId = envIdOf(t.e)
            if envId and not UI.Waits.caughtUp[envId] and UI.Waits.NeedsYou(t.s) and not t.set and not t.sn
                and not seen[UI.Waits.Key(envId, t.id)] and not UI.Waits.Reading(envId, t.id) then
                local onScreen = false
                for _, toast in ipairs(toasts) do
                    onScreen = onScreen or (toast.threadId == t.id and toast.envId == envId)
                end
                if not onScreen then showToast({ s = t.s, t = t.t or "", id = t.id, e = envId }) end
            end
        end
    end
    for envId in pairs(listed) do UI.Waits.caughtUp[envId] = true end
end

-- What the companion says about commands sent from here: a failed one gives its text
-- back (and drops its "(sending)" echo, or the "Sending…" on Send answer); a started
-- thread opens, if you are still in the New Thread composer.
local function takeOutcomes(data)
    local said
    -- Only this session's outcomes: an earlier session's reuse command numbers.
    local outcomes = ns.Link.IsCurrent(data) and type(data.out) == "table" and data.out or {}
    for _, o in ipairs(outcomes) do
        if type(o) == "table" then UI.TakeAgents(o) end
        if type(o) == "table" and stopping and o.s == stopping.s then
            if o.ok and o.st == "stopping" then
                stopping.taken = true
            elseif o.ok and o.st == "forced" then
                stopping = nil
            else
                stopping = nil
                said = o.ok and "Nothing to stop: the run had already ended." or format("|cffff4040Couldn't stop: %s|r", tostring(o.x or "failed"))
            end
        end
        local sent = type(o) == "table" and awaiting[o.s]
        if sent then
            awaiting[o.s] = nil
            if sent.kind == "snoozeAt" then
                UI.RowActions.SnoozeOutcome(o)
            elseif sent.kind == "copy" then
                -- A copy a newer click replaced says nothing: the newer one's icon speaks.
                if UI.Copy.Outcome(o.s, o.ok) and not o.ok then said = format("|cffff4040Couldn't copy: %s|r", tostring(o.x or "failed")) end
            elseif o.ok then
                if sent.kind == "new" and o.id and selected and selected.new then
                    selected = { env = o.env or selected.env, id = o.id }
                    UI.History.Visit(selected.env, selected.id)
                    scrollToEnd = true
                end
            else
                if sent.text and input:GetText() == "" then UI.SetBoxText(input, sent.text) end
                if sent.fresh then Paste.fresh[sent.fresh] = true end
                if echo and echo.s == o.s then echo = nil end
                if sent.kind == "answer" then askState.sent = nil end
                if sent.kind == "model" then Selectors.Refused(o.s) end
                local what = sent.kind == "new" and "Couldn't start the thread" or (sent.kind == "answer" and "Answer not sent")
                    or (sent.kind == "play" and "Couldn't play it")
                    or (sent.kind == "paste" and "Not pasted") or (sent.kind == "model" and "Model not changed") or "Not sent"
                said = format("|cffff4040%s: %s|r%s", what, tostring(o.x or "failed"), sent.text and " (your text is back in the box)" or "")
            end
        end
    end
    -- An older companion (no session, no outcomes) opens a thread it started without saying
    -- so: once it has acked the Start, a thread in its view is the new one.
    if data.u == nil and data.out == nil and ns.Link.IsMine(data) and selected and selected.new
        and type(data.view) == "table" and data.view.id then
        for s, sent in pairs(awaiting) do
            if sent.kind == "new" and type(data.ack) == "number" and data.ack >= s then
                awaiting[s] = nil
                selected = { env = envIdOf(data.view.e) or selected.env, id = data.view.id }
                UI.History.Visit(selected.env, selected.id)
                scrollToEnd = true
                break
            end
        end
    end
    -- An older companion never reports: don't keep them forever.
    for s, sent in pairs(awaiting) do
        if GetTime() - sent.at > 300 then awaiting[s] = nil end
    end
    return said
end

function UI.OnInbox(data)
    announce(data)
    inbox = data
    UI.TrackUnread(data)
    UI.TrackWoke(data)
    UI.Waits.CatchUp(data)
    if not restartSaid and restartNote() then
        restartSaid = true
        print("|cff8f8fffT3 WoW|r |cffff8000" .. restartNote() .. ".|r")
    end
    if type(data.t3u) == "string" and data.t3u ~= t3UpdateSaid then
        t3UpdateSaid = data.t3u
        print("|cff8f8fffT3 WoW|r |cffffd100" .. data.t3u .. ".|r")
    end
    if not UI.companionSaid and UI.CompanionNote() then
        UI.companionSaid = true
        print("|cff8f8fffT3 WoW|r |cffff8000" .. UI.CompanionNote() .. UI.Companion.updateHint .. ".|r")
    end
    -- A refused command's line stays 30 seconds through the updates after it, as the
    -- companion's notes do: the next update would otherwise clear it within a second.
    local said = takeOutcomes(data)
    if said then
        notice, UI.noticeKept = said, GetTime() + 30
    elseif not UI.noticeKept or GetTime() >= UI.noticeKept then
        notice, UI.noticeKept = nil, nil
    end
    -- The run ended (or the thread dropped off the list's working states): Stop is done.
    local t = stopping and listedThread(stopping.env, stopping.id)
    if t and not UI.Stoppable(t.s) then stopping = nil end
    UI.Refresh(drawnAsIs())
end

-- The companion moved to another T3 sign-in (see Link.ForgetLogin): the previous one's
-- threads, open thread (its Stopping… and a message being copied), question,
-- notifications and waiting outcomes go. What you typed stays in the box, and chat says
-- "connected to T3" again once the new one's update is in.
function UI.ForgetLogin()
    inbox, selected, echo, notice, stopping, UI.noticeKept = nil, nil, nil, nil, nil, nil
    UI.History.list, UI.History.at, UI.History.pending = {}, 0, nil
    UI.Quote.Clear()
    UI.Copy.state = false
    UI.Copy.Reset()
    copyBox:Hide()
    UI.RowActions.snoozeBox:Hide()
    awaiting = {}
    Paste.fresh = {}
    askState.k, askState.picks, askState.sent, askState.sentAt = nil, {}, nil, nil
    Selectors.Forget()
    announced = false
    UI.Waits.caughtUp = {}
    T3WoWDB.seenWaiting = nil
    T3WoWDB.unread, T3WoWDB.lastStatus, T3WoWDB.snoozed, T3WoWDB.woke = nil, nil, nil, nil
    while #toasts > 0 do removeToast(toasts[#toasts]) end
    UI.Refresh()
end

function UI.Notice(text)
    notice, UI.noticeKept = text, nil
    UI.Refresh()
end

function UI.IsShown() return frame:IsShown() end

function selectThread(envId, threadId, ro)
    selected = { env = envId, id = threadId, ro = ro }
    UI.Quote.Clear()
    UI.Copy.Reset()
    UI.History.Visit(envId, threadId, ro)
    scrollToEnd = true
    copyBox:Hide()
    -- As in T3 Code, opening a thread dismisses its notifications, as clicking one does.
    for index = #toasts, 1, -1 do
        local toast = toasts[index]
        if toast.threadId == threadId and toast.envId == envId then
            UI.Waits.MarkSeen(toast)
            removeToast(toast)
        end
    end
    ns.Link.Send({ t = "open", e = envId, id = threadId })
    UI.Refresh()
end

-- A thread from the list (its machine is an index into inbox.envs).
function UI.Select(thread) selectThread(envIdOf(thread.e) or "", thread.id) end

-- ---------------------------------------------------------------- resizing

-- Text wraps to the conversation's width, so a new width means laying the messages out again.
local function applyWidth()
    local width = messageWidth()
    messageChild:SetWidth(width)
    for _, fs in pairs(messageStrings) do fs:SetWidth(width - 8) end
    input:SetWidth(width - 24)
    copyEdit:SetWidth(width - 8)
end

-- A new theme (or the saved one, at login) changes sizes and colors drawn per thread: lay
-- everything out again.
Skin.OnApply(function()
    applyWidth()
    refreshThemeControls()
    UI.Refresh()
end)

-- The window follows the cursor itself rather than through StartSizing: from a window
-- placed by its center, StartSizing jumped past the cursor on the first click. And laying
-- the conversation out again at every new size made dragging stutter, so the conversation
-- is hidden while you drag and laid out once, when you let go.

frame:SetScript("OnSizeChanged", function()
    List.FitDock()
    if Sizing.from then
        input:SetWidth(messageWidth() - 24)
        return
    end
    applyWidth()
    if frame:IsShown() then renderView() end
end)

local function cursorPosition()
    local scale = frame:GetEffectiveScale()
    local x, y = GetCursorPosition()
    return x / scale, y / scale
end

function Sizing.Stop()
    if not Sizing.from then return end
    Sizing.from = nil
    Sizing.grip:SetScript("OnUpdate", nil)
    saveLayout()
    applyWidth()
    if frame:IsShown() then UI.Refresh() end -- shows the conversation again
end

-- Every frame of the drag: the bottom-right corner goes where the cursor moved, within the
-- size bounds and the screen (so being kept on screen never shoves the window).
function Sizing.Follow()
    if not IsMouseButtonDown("LeftButton") then return Sizing.Stop() end
    local from = Sizing.from
    local x, y = cursorPosition()
    local maxWidth = math.max(MIN_WIDTH, math.min(MAX_WIDTH, UIParent:GetWidth() - frame:GetLeft()))
    local maxHeight = math.max(MIN_HEIGHT, math.min(MAX_HEIGHT, frame:GetTop()))
    local width = math.floor(math.min(maxWidth, math.max(MIN_WIDTH, from.w + x - from.x)) + 0.5)
    local height = math.floor(math.min(maxHeight, math.max(MIN_HEIGHT, from.h + from.y - y)) + 0.5)
    if width ~= from.lastW or height ~= from.lastH then
        from.lastW, from.lastH = width, height
        frame:SetSize(width, height)
    end
end

local grip = CreateFrame("Button", nil, frame)
Sizing.grip = grip
grip:SetSize(16, 16)
grip:SetPoint("BOTTOMRIGHT", -2, 2)
grip:SetFrameLevel(frame:GetFrameLevel() + 10)
grip.glyph = Skin.Glyph(grip, "grip", 16, "dim")
grip.glyph:SetAllPoints()
grip:SetScript("OnMouseDown", function(self, mouse)
    if mouse ~= "LeftButton" then return end
    -- Pin the top-left corner where it is, so only the bottom-right one moves.
    local left, top = frame:GetLeft(), frame:GetTop()
    frame:ClearAllPoints()
    frame:SetPoint("TOPLEFT", UIParent, "BOTTOMLEFT", left, top)
    local x, y = cursorPosition()
    Sizing.from = { x = x, y = y, w = frame:GetWidth(), h = frame:GetHeight() }
    messageScroll:Hide()
    self:SetScript("OnUpdate", Sizing.Follow)
end)
grip:SetScript("OnMouseUp", Sizing.Stop)
grip:SetScript("OnHide", Sizing.Stop)
grip:SetScript("OnEnter", function(self)
    Skin.SetGlyphColor(self.glyph, "text")
    Skin.Tooltip:SetOwner(self, "ANCHOR_RIGHT")
    Skin.Tooltip:AddLine("Drag to resize")
    Skin.Tooltip:AddLine("Right-click to reset the size")
    Skin.Tooltip:Show()
end)
grip:SetScript("OnLeave", function(self)
    Skin.SetGlyphColor(self.glyph, "dim")
    Skin.Tooltip:Hide()
end)
grip:RegisterForClicks("RightButtonUp")
grip:SetScript("OnClick", function()
    frame:SetSize(WIDTH, HEIGHT)
    saveLayout()
    UI.Refresh()
end)

frame:SetScript("OnShow", function()
    restoreLayout()
    UI.diedOpen = nil
    UI.Fade.Opened()
    -- The companion looks for Ctrl+V (Cmd+V on a Mac) only while this window is open.
    ns.Link.Send({ t = "ui", o = true })
    scrollToEnd = true -- reopening the window also lands on the latest message
    UI.Refresh()
end)
frame:SetScript("OnHide", function()
    -- Dying closes every window (the game's CloseAllWindows): this one opens again after.
    UI.diedOpen = UnitIsDead ~= nil and UnitIsDead("player") or nil
    ns.Link.Send({ t = "ui", o = false })
end)

-- The mouse's side buttons, with the pointer on the window. This is the game-wide click
-- event because the rows and the message box keep clicks from the window's OnMouseDown.
frame:RegisterEvent("GLOBAL_MOUSE_DOWN")
-- Alive again, after dying closed the window: resurrected before releasing (PLAYER_ALIVE,
-- which releasing to a ghost fires too) or back in your body after (PLAYER_UNGHOST).
frame:RegisterEvent("PLAYER_ALIVE")
frame:RegisterEvent("PLAYER_UNGHOST")
frame:SetScript("OnEvent", function(_, event, mouse)
    if event ~= "GLOBAL_MOUSE_DOWN" then
        if UI.diedOpen and not UnitIsDeadOrGhost("player") then frame:Show() end
        return
    end
    local step = (mouse == "Button4" and -1) or (mouse == "Button5" and 1)
    if not step or not frame:IsVisible() or not frame:IsMouseOver() then return end
    if T3WoWPictureZoom and T3WoWPictureZoom:IsShown() then return end -- it covers the window
    UI.History.Step(step)
end)

local ticker = 0
frame:SetScript("OnUpdate", function(_, delta)
    UI.History.Land()
    UI.Fade.Step(delta)
    ticker = ticker + delta
    if ticker < 1 then return end
    ticker = 0
    UI.Work.Tick()
    -- No word on an answer for a while: let it be sent again.
    if askState.sent and GetTime() - (askState.sentAt or 0) >= ANSWER_TIMEOUT then
        askState.sent = nil
        renderView()
    end
    if stopping and GetTime() - stopping.at >= STOP_TIMEOUT then
        notice = stopping.taken and "Still running after Stop."
            or "No word back on Stop: press it again."
        UI.noticeKept = nil
        stopping = nil
    end
    renderStatus()
end)

function UI.Toggle() frame:SetShown(not frame:IsShown()) end
