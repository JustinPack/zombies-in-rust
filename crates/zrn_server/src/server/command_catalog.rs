//! Shared grammar for the trusted console and isolated command objects.
//! No host callbacks are made available to scripts.
use mlua::{ChunkMode,Lua,Table};
use Kind::*;
#[derive(Clone,Copy)]
enum Kind { Text, Token, Digits, Word, Flag, Item }
impl Kind {
    fn pattern(self)->&'static str {
        match self {
            Text=>"(.+)",Token=>r"(\S+)",Digits=>r"(\d+)",Word=>r"(\w+)",
            Flag=>"(-true|-false)",Item=>"([a-zA-Z0-9.-]*[a-zA-Z][a-zA-Z0-9_.-]*)",
        }
    }
    fn accepts(self,v:&str)->bool {
        if v.is_empty() || v.chars().any(char::is_control) {return false}
        match self {
            Text=>true,
            Token=>!v.bytes().any(|b|b.is_ascii_whitespace()),
            Digits=>v.bytes().all(|b|b.is_ascii_digit()),
            Word=>v.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'_'),
            Flag=>matches!(v,"-true"|"-false"),
            Item=>{
                let mut letter=false;
                for b in v.bytes() {
                    if b.is_ascii_alphabetic() {letter=true}
                    else if !b.is_ascii_digit() && !matches!(b,b'.'|b'-') && !(letter && b==b'_') {return false}
                }
                letter
            }
        }
    }
}
struct Variant {
    label:&'static str,
    required:&'static [Kind],
    optional:Option<Kind>,
}
struct Spec {
    class:&'static str,
    aliases:&'static [&'static str],
    help:&'static str,
    capability:&'static str,
    disabled:bool,
    variants:&'static [Variant],
}
// Generated with tools/command_catalog.py.
const COMMANDS:&[Spec]=&[
    Spec{class:"ServerMessageCommand", aliases:&["servermsg"], help:"UI_ServerOptionDesc_ServerMsg", capability:"DisplayServerMessage", disabled:false, variants:&[Variant{label:"NO_ARGUMENT_NAME", required:&[Text], optional:None}]},
    Spec{class:"ConnectionsCommand", aliases:&["connections", "list"], help:"UI_ServerOptionDesc_Connections", capability:"SeePlayersConnected", disabled:true, variants:&[]},
    Spec{class:"ReleaseSafehouseCommand", aliases:&["releasesafehouse"], help:"UI_ServerOptionDesc_ReleaseSafeHouse", capability:"CanSetupSafehouses", disabled:false, variants:&[Variant{label:"NO_ARGUMENT_NAME", required:&[Text], optional:None}]},
    Spec{class:"StartRainCommand", aliases:&["startrain"], help:"UI_ServerOptionDesc_StartRain", capability:"StartStopRain", disabled:false, variants:&[Variant{label:"NO_ARGUMENT_NAME", required:&[], optional:Some(Digits)}]},
    Spec{class:"StopRainCommand", aliases:&["stoprain"], help:"UI_ServerOptionDesc_StopRain", capability:"StartStopRain", disabled:false, variants:&[]},
    Spec{class:"AddUserToSafehouseCommand", aliases:&["addtosafehouse"], help:"UI_ServerOptionDesc_AddToSafehouse", capability:"CanSetupSafehouses", disabled:false, variants:&[Variant{label:"NO_ARGUMENT_NAME", required:&[Text,Text], optional:None}]},
    Spec{class:"KickUserFromSafehouseCommand", aliases:&["kickfromsafehouse"], help:"UI_ServerOptionDesc_KickFromSafehouse", capability:"CanSetupSafehouses", disabled:false, variants:&[Variant{label:"NO_ARGUMENT_NAME", required:&[Text,Text], optional:None}]},
    Spec{class:"HelpCommand", aliases:&["help"], help:"UI_ServerOptionDesc_Help", capability:"LoginOnServer", disabled:false, variants:&[Variant{label:"NO_ARGUMENT_NAME", required:&[], optional:Some(Word)}]},
    Spec{class:"PlayersCommand", aliases:&["players"], help:"UI_ServerOptionDesc_Players", capability:"SeePlayersConnected", disabled:false, variants:&[]},
    Spec{class:"AddItemCommand", aliases:&["additem"], help:"UI_ServerOptionDesc_AddItem", capability:"AddItem", disabled:false, variants:&[Variant{label:"add item to player", required:&[Text,Item], optional:Some(Digits)},Variant{label:"add item to me", required:&[Item], optional:Some(Digits)}]},
    Spec{class:"AddXPCommand", aliases:&["addxp"], help:"UI_ServerOptionDesc_AddXp", capability:"AddXP", disabled:false, variants:&[Variant{label:"NO_ARGUMENT_NAME", required:&[Text,Token], optional:Some(Flag)}]},
    Spec{class:"ListCommand", aliases:&["list"], help:"UI_ServerOptionDesc_List", capability:"LoginOnServer", disabled:false, variants:&[Variant{label:"NO_ARGUMENT_NAME", required:&[Text], optional:None}]},
    Spec{class:"StopWeatherCommand", aliases:&["stopweather"], help:"UI_ServerOptionDesc_StopWeather", capability:"StartStopRain", disabled:false, variants:&[]},
    Spec{class:"StartStormCommand", aliases:&["startstorm"], help:"UI_ServerOptionDesc_StartStorm", capability:"StartStopRain", disabled:false, variants:&[Variant{label:"NO_ARGUMENT_NAME", required:&[], optional:Some(Digits)}]},
    Spec{class:"SetTimeSpeedCommand", aliases:&["setTimeSpeed", "sts"], help:"UI_ServerOptionDesc_SetTimeSpeed", capability:"ConnectWithDebug", disabled:false, variants:&[Variant{label:"NO_ARGUMENT_NAME", required:&[Digits], optional:None}]},
    Spec{class:"RemoveMapSymbolsForUserCommand", aliases:&["removemapsymbolsforuser"], help:"UI_ServerOptionDesc_RemoveMapSymbolsForUser", capability:"EditMapSymbols", disabled:false, variants:&[Variant{label:"Remove Map Symbols For User", required:&[Text], optional:None}]},
];
impl Spec {
    fn label(&self,args:&[&str])->Option<&'static str> {
        if self.variants.is_empty() && args.is_empty() {return Some("NO_ARGUMENT_NAME")}
        self.variants.iter().find_map(|variant| {
            let (required,tail)=args.split_at_checked(variant.required.len())?;
            if !required.iter().zip(variant.required).all(|(s,arg)|arg.accepts(s)) {return None}
            match tail {
                []=>Some(variant.label),
                [value] if variant.optional.is_some_and(|arg|arg.accepts(value))=>Some(variant.label),
                _=>None,
            }
        })
    }
}
fn lookup(name:&str)->Option<&'static Spec> {
    COMMANDS.iter().find(|spec|!spec.disabled && spec.aliases.iter().any(|a|name.eq_ignore_ascii_case(a)))
}
pub(super) fn split(mut rest:&str)->Option<Vec<&str>> {
    let mut parts=Vec::new();
    while !rest.is_empty() {
        let (arg,tail)=if let Some(quoted)=rest.strip_prefix('"') {
            let pair=quoted.split_once('"')?;
            if !pair.1.is_empty() && !pair.1.starts_with(char::is_whitespace) {return None}
            pair
        } else {
            rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len()))
        };
        if arg.chars().any(char::is_control) {return None}
        parts.push(arg);
        rest=tail.trim_start();
    }
    Some(parts)
}
pub(super) fn canonical(parts:&[&str])->Option<&'static str> {
    let (name,rest)=parts.split_first()?;
    let spec=lookup(name)?;
    // The host accepts additional creation options and a free-form message body.
    if !matches!(spec.aliases[0],"additem"|"servermsg") {spec.label(rest)?;}
    Some(spec.aliases[0])
}
pub(super) fn help(args:&[&str],catalog:Option<&super::lua::TranslationCatalog>)->bool {
    let line=|s:&Spec| {
        let mut usage=String::new();
        for alias in s.aliases {
            if !usage.is_empty() {usage.push_str(" / ")}
            usage.push_str(alias);
        }
        let description=catalog.and_then(|c|c.command_label(s.help));
        if let Some(text)=description {
            eprintln!("* {usage}  {text}");
        } else {
            let suffix=match s.class {
                "HelpCommand"=>" [command]",
                "AddItemCommand"=>" <user> <item> [count] [condition] [uses=fraction]",
                "AddXPCommand"=>" <user> <perk>=<amount> [-true|-false]",
                "ServerMessageCommand"=>" <message>",
                "ReleaseSafehouseCommand"=>" <title>",
                "AddUserToSafehouseCommand"|"KickUserFromSafehouseCommand"=>" <title> <user>",
                "StartRainCommand"=>" [percent]",
                "StartStormCommand"=>" [hours]",
                "SetTimeSpeedCommand"=>" <0-100>",
                "RemoveMapSymbolsForUserCommand"=>" <user>",
                _=>"",
            };
            eprintln!("* {usage}{suffix}");
        }
    };
    let native=|s:&&Spec|!s.disabled && s.class!="ListCommand";
    match args {
        []=>{
            let mut supported:Vec<_>=COMMANDS.iter().filter(native).collect();
            supported.sort_by_key(|s|s.aliases[0]);
            for s in supported {line(s)}
        }
        [name]=>{
            let Some(s)=lookup(name).filter(native) else {return false};
            line(s);
        }
        _=>return false,
    }
    true
}
pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let records=lua.create_table()?;
    for (i,s) in COMMANDS.iter().enumerate() {
        let record=lua.create_table()?;
        record.raw_set("class",s.class)?;
        record.raw_set("names",lua.create_sequence_from(s.aliases.iter().copied())?)?;
        record.raw_set("help",s.help)?;
        record.raw_set("disabled",s.disabled)?;
        record.raw_set("cap",s.capability)?;
        let args=lua.create_table()?;
        for (j,v) in s.variants.iter().enumerate() {
            let arg=lua.create_table()?;
            arg.raw_set("label",v.label)?;
            arg.raw_set("required",lua.create_sequence_from(v.required.iter().map(|k|k.pattern()))?)?;
            arg.raw_set("optional",v.optional.map(Kind::pattern).unwrap_or("no value"))?;
            args.raw_set(j+1,arg)?;
        }
        record.raw_set("args",args)?;
        records.raw_set(i+1,record)?;
    }
    let parse=lua.create_function(|lua,(class,input):(String,String)| {
        if input.len()>4096 {return Ok(None)}
        let Some(s)=COMMANDS.iter().find(|s|s.class==class && !s.disabled) else {return Ok(None)};
        let Some(parts)=split(input.trim()) else {return Ok(None)};
        let Some((name,args))=parts.split_first() else {return Ok(None)};
        if !s.aliases.iter().any(|a|name.eq_ignore_ascii_case(a)) {return Ok(None)}
        let row=lua.create_table()?;
        row.raw_set("input",lua.create_sequence_from(args.iter().copied())?)?;
        row.raw_set("label",s.label(args))?;
        Ok(Some(row))
    })?;
    lua.load(SCRIPT).set_mode(ChunkMode::Text).call::<()>((api.clone(),records,parse))
}
const SCRIPT:&str=r#"
local api,records,parse=...
local classes,types={},{}
local base={}
CommandBase=base
CommandHelp={}
CommandName={}
DisabledCommand={}
CommandArgs={}
RequiredCapability={}
local function copy(src)
    local dst={}
    for i,v in ipairs(src) do dst[i]=v end
    return dst
end
local function kind(obj) return types[obj] or types[obj and obj.class] end
function base.getSubClasses() return copy(classes) end
function base.findCommandCls(text)
    local name=text:match('^([%w_]+)')
    if name then
        for _,cls in ipairs(classes) do
            local row=types[cls]
            if not row.disabled then
                for _,v in ipairs(row.names) do if v:lower()==name:lower() then return cls end end
            end
        end
    end
end
function base.getCommandName(obj) return kind(obj).names[1] end
function base.isDisabled(obj) return kind(obj).disabled end
function base.getAnnotation(annotation,cls)
    local row=kind(cls)
    if not row then return end
    if annotation==CommandHelp then
        return {helpText=function() return row.help end,shouldTranslated=function() return true end}
    elseif annotation==CommandName and #row.names==1 then
        return {name=function() return row.names[1] end}
    elseif annotation==DisabledCommand and row.disabled then return {}
    elseif annotation==CommandArgs and #row.args==1 then return base.getCommandArgVariants(cls)[1]
    elseif annotation==RequiredCapability then return base.getRequiredCapabilities(cls)[1] end
end
function base.getHelp(obj)
    local note=base.getAnnotation(CommandHelp,obj)
    if note then return note:shouldTranslated() and getText(note:helpText()) or note:helpText() end
end
function base:hasHelp() return kind(self).help~=nil end
function base:getExecutorUsername() return self.username end
function base:getRole() return self.role end
function base:getCommand() return self.input end
function base:isCommandComeFromServerConsole() return self.connection==nil end
function base:getCommandArg(index) return self.args[index+1] end
function base:getCommandArgsCount() return #self.args end
function base:hasOptionalArg(index) return index>=0 and index<#self.args end
local function variant(v)
    return {argName=function() return v.label end,required=function() return copy(v.required) end,
        optional=function() return v.optional end,varArgs=function() return false end}
end
function base:getCommandArgVariants()
    local args={}
    for i,v in ipairs(kind(self).args) do args[i]=variant(v) end
    return args
end
function base:getRequiredCapabilities()
    local cap=api.enumClass('zombie.characters.Capability')[kind(self).cap]
    return {{argName=function() return 'NO_ARGUMENT_NAME' end,requiredCapability=function() return cap end}}
end
function base:invalidCommand()
    return self:getHelp() or getText('UI_command_arg_parse_failed',self.input)
end
function base:playerHasNoRightError()
    return getText('UI_has_no_right_to_execute_command',self.username,self.input)
end
function base:parseCommand()
    local result=self.result
    self.parsed=true
    self.valid=result~=nil and result.label~=nil
    self.args=self.valid and copy(result.input) or {}
    if self.valid then self.argsName=result.label self.message=''
    else self.message=self:invalidCommand() end
    return self.valid
end
function base:isParsingSuccessful()
    if not self.parsed then self:parseCommand() end
    return self.valid
end
function base:PlayerSatisfyRequiredRights(label)
    local default
    for _,r in ipairs(self:getRequiredCapabilities()) do
        if r:argName()==label then return self.role:hasCapability(r:requiredCapability()) end
        if r:argName()=='NO_ARGUMENT_NAME' then default=r end
    end
    return default~=nil and self.role:hasCapability(default:requiredCapability())
end
function base:canBeExecuted()
    if not self:isParsingSuccessful() then return false end
    if not self:PlayerSatisfyRequiredRights(self.argsName) then
        self.message=self:playerHasNoRightError()
        return false
    end
    return true
end
local function help(cmd)
    local name=cmd:getCommandArg(0)
    if name then
        local cls=base.findCommandCls(name)
        return cls and base.getHelp(cls) or 'Unknown command /'..name
    end
    local rows={}
    for _,cls in ipairs(classes) do
        if not base.isDisabled(cls) then
            rows[#rows+1]='* '..base.getCommandName(cls)..' : '..base.getHelp(cls)
        end
    end
    table.sort(rows)
    table.insert(rows,1,'List of server commands : ')
    return table.concat(rows,cmd.connection and ' <LINE> ' or '\n')
end
local function list(name)
    if name:lower()~='animals' then return 'Subsystem error: '..name end
    local rows={'Server animals list:\n'}
    local animals=AnimalInstanceManager.getInstance():getAnimals():asList()
    for i=0,animals:size()-1 do
        local a=animals:get(i)
        if a then
            rows[#rows+1]='* '..a:getOnlineID()..' '..a:getAnimalType()..' '..a:getBreed():getName()
                ..' '..(a:getHutch() and 'hutch' or 'world')..'\n'
        end
    end
    return table.concat(rows)
end
local function create(row)
    local cls=setmetatable({},{__index=base,__metatable=false})
    classes[#classes+1]=cls
    types[cls]=row
    function cls.new(username,role,line,conn)
        local result=parse(row.class,line)
        return setmetatable({class=cls,input=line,username=username,connection=conn,role=role,
            args=result and copy(result.input) or {},result=result},{__index=cls,__metatable=false})
    end
    -- Commands that query script data can run here. The native console
    -- handles world changes independently of all VM-provided roles.
    if row.class=='HelpCommand' or row.class=='ListCommand' then
        function cls:Execute()
            if not self:canBeExecuted() then return self.message end
            if row.class=='HelpCommand' then return help(self) end
            return list(self:getCommandArg(0))
        end
        if row.class=='ListCommand' then cls.List=list ListCommand=cls else HelpCommand=cls end
    end
end
for _,row in ipairs(records) do create(row) end
"#;
