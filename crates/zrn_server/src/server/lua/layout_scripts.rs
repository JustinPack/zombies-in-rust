use super::{ChunkMode,Lua,Table};

pub(super) fn install(lua:&Lua,api:&Table)->mlua::Result<()> {
    let narrow=lua.create_function(|_,n:f32|Ok(n))?;
    lua.load(METHODS).set_mode(ChunkMode::Text).call::<()>((api.clone(),VARIABLES,narrow))
}

const VARIABLES:&str=r#"
xuiLuaClass|String|xuiLuaClass|ISUIElement|Forbidden|8999|1|1|
xuiKey|String|xuiKey|@uuid|Forbidden|8998|1|0|
xuiStyle|String|xuiStyle||Forbidden|8997|0|1|
xuiCustomDebug|String|xuiCustomDebug||Forbidden|8996|1|1|
x|Unit|x|0.0|Forbidden|8995|1|0|
y|Unit|y|0.0|Forbidden|8994|1|0|
width|Unit|width|0.0|No|8993|1|0|
height|Unit|height|0.0|No|8992|1|0|
vector|Vector|vector|x,y,width,height|IfSet|8991|1|0|getVector
posAlign|VectorPosAlign|vectorPosAlign|VectorPosAlign.TopLeft|Always|8990|1|0|getPosAlign
textAlign|TextAlign|textAlign||No|1000|1|0|getTextAlign
minimumWidth|Float|minimumWidth||IfSet|1000|1|0|getMinimumWidth
minimumHeight|Float|minimumHeight||IfSet|1000|1|0|getMinimumHeight
maximumWidth|Float|maximumWidth||IfSet|1000|1|0|
maximumHeight|Float|maximumHeight||IfSet|1000|1|0|
scaledWidth|Float|scaledWidth||IfSet|1000|1|0|
scaledHeight|Float|scaledHeight||IfSet|1000|1|0|
|Unit|maximumHeightPercent|-1.0|IfSet|1000|1|0|
paddingTop|Unit|paddingTop|0.0|IfSet|1000|1|0|
paddingRight|Unit|paddingRight|0.0|IfSet|1000|1|0|
paddingBottom|Unit|paddingBottom|0.0|IfSet|1000|1|0|
paddingLeft|Unit|paddingLeft|0.0|IfSet|1000|1|0|
padding|Spacing|padding|paddingTop,paddingRight,paddingBottom,paddingLeft|IfSet|1000|1|0|getPadding
marginTop|Unit|marginTop|0.0|IfSet|1000|1|0|
marginRight|Unit|marginRight|0.0|IfSet|1000|1|0|
marginBottom|Unit|marginBottom|0.0|IfSet|1000|1|0|
marginLeft|Unit|marginLeft|0.0|IfSet|1000|1|0|
margin|Spacing|margin|marginTop,marginRight,marginBottom,marginLeft|IfSet|1000|1|0|getMargin
icon|Texture|icon||IfSet|1000|1|0|getIcon
iconX|Unit|icon_x|0.0|No|1000|1|0|
iconY|Unit|icon_y|0.0|No|1000|1|0|
iconWidth|Unit|icon_width|0.0|No|1000|1|0|
iconHeight|Unit|icon_height|0.0|No|1000|1|0|
iconVector|Vector|icon_vector|iconX,iconY,iconWidth,iconHeight|IfSet|1000|1|0|getIconVector
image|Texture|image||IfSet|1000|1|0|
imageX|Unit|image_x|0.0|No|1000|1|0|
imageY|Unit|image_y|0.0|No|1000|1|0|
imageWidth|Unit|image_width|0.0|No|1000|1|0|
imageHeight|Unit|image_height|0.0|No|1000|1|0|
imageVector|Vector|image_vector|imageX,imageY,imageWidth,imageHeight|IfSet|1000|1|0|
anchorLeft|Boolean|anchorLeft||IfSet|1000|1|0|getAnchorLeft
anchorRight|Boolean|anchorRight||IfSet|1000|1|0|getAnchorRight
anchorTop|Boolean|anchorTop||IfSet|1000|1|0|getAnchorTop
anchorBottom|Boolean|anchorBottom||IfSet|1000|1|0|getAnchorBottom
animationList|StringList|animationList||IfSet|1000|1|0|getAnimationList
|Float|r|1.0|IfSet|1000|1|0|
|Float|g|1.0|IfSet|1000|1|0|
|Float|b|1.0|IfSet|1000|1|0|
|Float|a|1.0|IfSet|1000|1|0|
|Float|textR|1.0|IfSet|1000|1|0|
|Float|textG|1.0|IfSet|1000|1|0|
|Float|textB|1.0|IfSet|1000|1|0|
animationTime|Float|animationTime|1.0|IfSet|1000|1|0|getAnimationTime
|Float|boxSize|16.0|IfSet|1000|1|0|
|Float|bubblesAlpha|1.0|IfSet|1000|1|0|
|Float|contentTransparency|1.0|IfSet|1000|1|0|
|Float|currentValue|1.0|IfSet|1000|1|0|
|Float|differenceAlpha|1.0|IfSet|1000|1|0|
|Float|gradientAlpha|1.0|IfSet|1000|1|0|
|Float|itemGap|4.0|IfSet|1000|1|0|
|Float|itemheight|30.0|IfSet|1000|1|0|
|Float|itemHgt|30.0|IfSet|1000|1|0|
|Float|itemPadY|10.0|IfSet|1000|1|0|
|Float|ledBlinkSpeed|0.0|IfSet|1000|1|0|
|Float|leftMargin|0.0|IfSet|1000|1|0|
|Float|minValue|0.0|IfSet|1000|1|0|
|Integer|maxLength|1|IfSet|1000|1|0|
|Integer|maxLines|1|IfSet|1000|1|0|
|Float|maxValue|0.0|IfSet|1000|1|0|
|Float|scrollX|0.0|IfSet|1000|1|0|
|Float|shiftValue|0.0|IfSet|1000|1|0|
|Float|stepValue|0.0|IfSet|1000|1|0|
|Float|tabHeight|0.0|IfSet|1000|1|0|
|Float|tabPadX|20.0|IfSet|1000|1|0|
|Float|tabTransparency|1.0|IfSet|1000|1|0|
|Float|textTransparency|1.0|IfSet|1000|1|0|
|Float|textGap|4.0|IfSet|1000|1|0|
|Float|triangleWidth|1.0|IfSet|1000|1|0|
|FontType|defaultFont|UIFont.NewSmall|IfSet|1000|1|0|
font|FontType|font|UIFont.Small|IfSet|1000|1|0|getFont
font2|FontType|font2|UIFont.Small|IfSet|1000|1|0|getFont2
font3|FontType|font3|UIFont.Small|IfSet|1000|1|0|getFont3
|FontType|titleFont|UIFont.Small|IfSet|1000|1|0|
|Texture|bubblesTex||IfSet|1000|1|0|
|Texture|closeButtonTexture||IfSet|1000|1|0|
|Texture|collapseButtonTexture||IfSet|1000|1|0|
|Texture|gradientTex||IfSet|1000|1|0|
|Texture|infoBtn||IfSet|1000|1|0|
|Texture|invbasic||IfSet|1000|1|0|
|Texture|lcdback||IfSet|1000|1|0|
|Texture|lcdfont||IfSet|1000|1|0|
|Texture|ledBackTexture||IfSet|1000|1|0|
|Texture|ledTexture||IfSet|1000|1|0|
|Texture|resizeimage||IfSet|1000|1|0|
|Texture|pinButtonTexture||IfSet|1000|1|0|
|Texture|progressTexture||IfSet|1000|1|0|
|Texture|statusbarbkg||IfSet|1000|1|0|
texture|Texture|texture||IfSet|1000|1|0|getTexture
textureBackground|Texture|textureBackground||IfSet|1000|1|0|getTextureBackground
|Texture|texBtnLeft||IfSet|1000|1|0|
|Texture|texBtnRight||IfSet|1000|1|0|
textureOverride|Texture|textureOverride||IfSet|1000|1|0|getTextureOverride
tickTexture|Texture|tickTexture||IfSet|1000|1|0|getTickTexture
|Texture|titlebarbkg||IfSet|1000|1|0|
|Color|altBgColor||IfSet|1000|1|0|
backDropTexCol|Color|backDropTexCol||IfSet|1000|1|0|getBackDropTexCol
backgroundColor|Color|backgroundColor||IfSet|1000|1|0|getBackgroundColor
backgroundColorHl|Color|backgroundColorHL||IfSet|1000|1|0|getBackgroundColorHL
backgroundColorHlInv|Color|backgroundColorHLInv||IfSet|1000|1|0|getBackgroundColorHLInv
backgroundColorHlVal|Color|backgroundColorHLVal||IfSet|1000|1|0|getBackgroundColorHLVal
backgroundColorMouseOver|Color|backgroundColorMouseOver||IfSet|1000|1|0|getBackgroundColorMouseOver
backgroundEmpty|Color|backgroundEmpty||IfSet|1000|1|0|getBackgroundEmpty
backgroundHover|Color|backgroundHover||IfSet|1000|1|0|getBackgroundHover
borderColor|Color|borderColor||IfSet|1000|1|0|getBorderColor
borderColorHl|Color|borderColorHL||IfSet|1000|1|0|getBorderColorHL
borderColorHlInv|Color|borderColorHLInv ||IfSet|1000|1|0|getBorderColorHLInv
borderColorHlVal|Color|borderColorHLVal||IfSet|1000|1|0|getBorderColorHLVal
borderInput|Color|borderInput||IfSet|1000|1|0|getBorderInput
borderInvalid|Color|borderInvalid||IfSet|1000|1|0|getBorderInvalid
borderLocked|Color|borderLocked||IfSet|1000|1|0|getBorderLocked
borderOutput|Color|borderOutput||IfSet|1000|1|0|getBorderOutput
borderValid|Color|borderValid||IfSet|1000|1|0|getBorderValid
|Color|buttonColor||IfSet|1000|1|0|
|Color|buttonMouseOverColor||IfSet|1000|1|0|
choicesColor|Color|choicesColor||IfSet|1000|1|0|getChoicesColor
|Color|detailInnerColor||IfSet|1000|1|0|
|Color|greyCol||IfSet|1000|1|0|
gridColor|Color|gridColor||IfSet|1000|1|0|getGridColor
hsbFactor|Color|hsbFactor||No|1000|1|0|getHsbFactor
|Color|ledCol||IfSet|1000|1|0|
|Color|ledColor||IfSet|1000|1|0|
|Color|ledColOff||IfSet|1000|1|0|
|Color|ledTextColor||IfSet|1000|1|0|
|Color|listHeaderColor||IfSet|1000|1|0|
|Color|progressColor||IfSet|1000|1|0|
|Color|sliderColor||IfSet|1000|1|0|
|Color|sliderBarBorderColor||IfSet|1000|1|0|
|Color|sliderBarColor||IfSet|1000|1|0|
|Color|sliderBorderColor||IfSet|1000|1|0|
|Color|sliderMouseOverColor||IfSet|1000|1|0|
textColor|Color|textColor||IfSet|1000|1|0|getTextColor
|Color|textBackColor||IfSet|1000|1|0|
textureColor|Color|textureColor||IfSet|1000|1|0|getTextureColor
|Color|widgetTextureColor||IfSet|1000|1|0|
|Boolean|allowDraggingTabs||IfSet|1000|1|0|
allowDropAlways|Boolean|allowDropAlways||IfSet|1000|1|0|getAllowDropAlways
|Boolean|allowTornOffTabs||IfSet|1000|1|0|
|Boolean|autoScale||IfSet|1000|1|0|
|Boolean|autosetheight||IfSet|1000|1|0|
background|Boolean|background||IfSet|1000|1|0|getBackground
|Boolean|center||IfSet|1000|1|0|
|Boolean|centerTabs||IfSet|1000|1|0|
|Boolean|clearStentil||IfSet|1000|1|0|
|Boolean|clip||IfSet|1000|1|0|
displayBackground|Boolean|displayBackground||IfSet|1000|1|0|getDisplayBackground
doBackDropTex|Boolean|doBackDropTex||IfSet|1000|1|0|getDoBackDropTex
doBorderLocked|Boolean|doBorderLocked||IfSet|1000|1|0|getDoBorderLocked
|Boolean|doButtons||IfSet|1000|1|0|
doHighlight|Boolean|doHighlight||IfSet|1000|1|0|getDoHighlight
doInvalidHighlight|Boolean|doInvalidHighlight||IfSet|1000|1|0|getDoInvalidHighlight
|Boolean|doLedBlink||IfSet|1000|1|0|
|Boolean|doScroll||IfSet|1000|1|0|
|Boolean|doTextBackdrop||IfSet|1000|1|0|
doToolTip|Boolean|doToolTip||IfSet|1000|1|0|getDoToolTip
doValidHighlight|Boolean|doValidHighlight||IfSet|1000|1|0|getDoValidHighlight
|Boolean|dragInside||IfSet|1000|1|0|
|Boolean|drawFrame||IfSet|1000|1|0|
drawGrid|Boolean|drawGrid||IfSet|1000|1|0|getDrawGrid
drawBackground|Boolean|drawBackground||IfSet|1000|1|0|getDrawBackground
drawBorder|Boolean|drawBorder||IfSet|1000|1|0|getDrawBorder
|Boolean|drawMeasures||IfSet|1000|1|0|
|Boolean|editable||IfSet|1000|1|0|
|Boolean|enable||IfSet|1000|1|0|
enableHeader|Boolean|enableHeader||IfSet|1000|1|0|
|Boolean|equalTabWidth||IfSet|1000|1|0|
|Boolean|keeplog||IfSet|1000|1|0|
|Boolean|isOn|false|IfSet|1000|1|0|
|Boolean|isVertical|false|IfSet|1000|1|0|
|Boolean|ledIsOn|false|IfSet|1000|1|0|
|Boolean|left|false|IfSet|1000|1|0|
moveWithMouse|Boolean|moveWithMouse|false|IfSet|1000|1|0|getMoveWithMouse
mouseEnabled|Boolean|mouseEnabled||IfSet|1000|1|0|getMouseEnabled
mouseOver|Boolean|mouseover|false|IfSet|1000|1|0|
pin|Boolean|pin||IfSet|1000|1|0|
resizable|Boolean|resizable||IfSet|1000|1|0|
storeItem|Boolean|storeItem||IfSet|1000|1|0|getStoreItem
|TranslateString|description||IfSet|1000|1|0|
|TranslateString|footNote||IfSet|1000|1|0|
mouseOverText|TranslateString|mouseovertext||IfSet|1000|1|0|getMouseOverText
name|TranslateString|name|NAME_NOT_SET|IfSet|1000|1|0|getName
title|TranslateString|title|TITLE_NOT_SET|IfSet|1000|1|0|getTitle
tooltip|TranslateString|tooltip||IfSet|1000|1|0|getTooltip
|TranslateString|toolTipText||IfSet|1000|1|0|
toolTipTextItem|TranslateString|toolTipTextItem||IfSet|1000|1|0|getToolTipTextItem
toolTipTextLocked|TranslateString|toolTipTextLocked||IfSet|1000|1|0|getToolTipTextLocked
|TranslateString|translation||IfSet|1000|1|0|
"#;

// A descriptor describes a field. Values, defaults with object identity,
// parent pointers and inherited styles belong to each layout instance.
const METHODS:&str=r#"
local api,schema,float=...
local manager=getScriptManager()
local category=api.enumClass('zombie.scripting.ui.XuiScriptType')
local kinds=api.enumClass('zombie.scripting.ui.XuiVarType')
local modes=api.enumClass('zombie.scripting.ui.XuiAutoApply')
local catalogs={FontType=api.enumClass('zombie.ui.UIFont'),
    TextAlign=api.enumClass('zombie.scripting.ui.TextAlign'),
    VectorPosAlign=api.enumClass('zombie.scripting.ui.VectorPosAlign')}
local function trim(s) return (s or ''):match('^%s*(.-)%s*$') end
local function split(s)
    local parts={}
    for token in (s..':'):gmatch('([^:]*):') do parts[#parts+1]=token end
    if s~='' then while parts[#parts]=='' do table.remove(parts) end end
    for i,v in ipairs(parts) do parts[i]=trim(v) end
    return parts
end
local function each(list,fn)
    for i=0,list:size()-1 do fn(list:get(i)) end
end
local function entries(map,fn)
    local it=map:entrySet():iterator()
    while it:hasNext() do
        local e=it:next()
        fn(e:getKey(),e:getValue())
    end
end
local function properties(block,fn)
    each(block.values,function(v)
        local k,value=trim(v:getKey()),trim(v:getValue())
        if k~='' and value~='' then fn(k,value) end
    end)
end
local M,script,var,layout={},{},{},{}
local nodeMT,varMT,layoutMT={__index=script},{__index=var},{__index=layout}
XuiManager=M
XuiScript={}
local function source(v)
    if v.exact then return v end
    if not v.valueSet and not v.ignore and v.parent:isLayout() then
        if v.style and v.style:isValueSet() then return v.style,category.Style end
        if v.defaultStyle and v.defaultStyle:isValueSet() then return v.defaultStyle,category.DefaultStyle end
    end
    return v,v.parent.scriptType
end
function var:getType() return self.kind end
function var:setUiOrder(order) self.order=order return order end
function var:getUiOrder() return self.order end
function var:getStyle() return self.style end
function var:getDefaultStyle() return self.defaultStyle end
function var:isStyle() return self.parent:isAnyStyle() end
function var:setScriptLoadEnabled(v) self.loadable=v end
function var:isScriptLoadEnabled() return self.loadable end
function var:setIgnoreStyling(v) self.ignore=v end
function var:isIgnoreStyling() return self.ignore end
function var:setDefaultValue(v) self.default=v end
function var:getDefaultValue() return self.default end
function var:setValue(v,percent)
    self.stored,self.valueSet=v,true
    if percent~=nil then self.percent=percent end
end
function var:setAutoApplyMode(mode) self.mode=mode end
function var:getAutoApplyMode() return self.mode end
function var:getLuaTableKey() return self.key end
var.getScriptKey=var.getLuaTableKey
function var:acceptsKey(k)
    if self.exact then return self.key==k end
    return self.key:lower()==k:lower()
end
function var:isValueSet()
    if self.parts then
        for _,part in ipairs(self.parts) do if part:isValueSet() then return true end end
        return false
    end
    return source(self).valueSet
end
function var:getValueType() local _,t=source(self) return t end
local function rawValue(v)
    local selected=source(v)
    if selected.valueSet then return selected.stored end
    return selected.default
end
function var:value()
    local v=rawValue(self)
    if self.family=='TranslateString' and v~=nil then return getText(v) end
    return v
end
function var:isPercent(s)
    if s~=nil then return s:sub(-1)=='%' end
    return source(self).percent==true
end
function var:getNum(s)
    local percent=self:isPercent(s)
    local n=float(tonumber(trim(percent and s:sub(1,-2) or s)) or 0)
    return percent and float(n/100) or n
end
function var:getTexture()
    local name=self:value()
    if name then return Texture.getSharedTexture(name) end
end
local function channel(k)
    return function(v) local c=v:value() return c and c[k] or 1 end
end
var.getR,var.getG,var.getB,var.getA=channel('r'),channel('g'),channel('b'),channel('a')
local function coordinates(i)
    return function(v) return v.parts[i]:value() end,function(v) return v.parts[i]:isPercent() end
end
var.getX,var.isxPercent=coordinates(1)
var.getY,var.isyPercent=coordinates(2)
var.getWidth,var.iswPercent=coordinates(3)
var.getHeight,var.ishPercent=coordinates(4)
var.getW,var.getH=var.getWidth,var.getHeight
var.getTop,var.isTopPercent=coordinates(1)
var.getRight,var.isRightPercent=coordinates(2)
var.getBottom,var.isBottomPercent=coordinates(3)
var.getLeft,var.isLeftPercent=coordinates(4)
function var:getValueString()
    if self.parts then
        local a={}
        for i,v in ipairs(self.parts) do a[i]=v:getValueString() end
        return table.concat(a,', ')
    end
    if self.family=='Color' then return table.concat({self:getR(),self:getG(),self:getB(),self:getA()},', ') end
    local value=rawValue(self)
    local text=value==nil and 'null' or tostring(value)
    if self.family=='Unit' and self:isPercent() then return text..'%' end
    return text
end
local function readColor(parent,s)
    local found=parent.xuiSkin and parent.xuiSkin:color(s) or Colors.GetColorByName(s)
    if found or not s:find(':',1,true) then return found end
    local words=split(s)
    local rgb=words[1] and words[1]:lower()=='rgb'
    local c=Color.new()
    for i,k in ipairs({'r','g','b','a'}) do
        local v=words[i+(rgb and 1 or 0)]
        if v then
            local n=tonumber(v)
            if not n then return nil end
            c[k]=float(float(n)/(rgb and 255 or 1))
        end
    end
    return c
end
function var:fromString(s)
    local t=self.family
    if self.parts then
        error(t=='Spacing' and 'spacing requires a compound layout value' or 'vector requires a compound layout value')
    end
    if t=='Unit' then self:setValue(self:getNum(s),self:isPercent(s))
    elseif t=='Boolean' then self:setValue(s:lower()=='true')
    elseif t=='Float' or t=='Double' then
        local n=tonumber(s)
        if n then self:setValue(t=='Float' and float(n) or n)
        elseif self.parent then self.parent:errorWithInfo('invalid '..t..' value for '..self.key) end
    elseif t=='Integer' then
        local n=tonumber(s)
        if n and s:match('^[+-]?%d+$') and n>=-2147483648 and n<=2147483647 then self:setValue(n) end
    elseif t=='Color' then
        local c=readColor(self.parent,s)
        if c then self:setValue(c) end
    elseif t=='StringList' then
        local list=ArrayList.new()
        for _,v in ipairs(split(s)) do list:add(v) end
        self:setValue(list)
    elseif catalogs[t] then
        if t=='FontType' then s=s:gsub('^UIFont%.','') end
        local value=catalogs[t][s]
        if value and type(value)=='table' then self:setValue(value) end
    else self:setValue(s) end
end
function var:load(k,s)
    if not self:acceptsKey(k) then return false end
    if not self.parts then self:fromString(s) return true end
    local words=split(s)
    if self.family=='Spacing' then
        if #words==1 then words={words[1],words[1],words[1],words[1]}
        elseif #words==2 then words={words[1],words[2],words[1],words[2]}
        elseif #words==3 then words[4]=words[2] end
    end
    for i=1,math.min(4,#words) do self.parts[i]:fromString(words[i]) end
    return true
end
local fields={}
local function projection(field) return function(node) return node[field] end end
for line in schema:gmatch('[^\r\n]+') do
    local a={}
    for token in (trim(line)..'|'):gmatch('([^|]*)|') do a[#a+1]=token end
    local name,t,key,value,mode,order,read,ignore,method=unpack(a)
    local def={name=name,family=t,key=key,kind=assert(kinds[t=='Spacing' and 'Vector' or t]),
        mode=assert(modes[mode]),order=tonumber(order),loadable=read=='1',ignore=ignore=='1'}
    if t=='Spacing' or t=='Vector' then
        def.children={}
        for k in value:gmatch('[^,]+') do def.children[#def.children+1]=k end
        def.ignore=true
        def.default=0
    elseif value=='@uuid' then def.uuid=true
    elseif t=='Boolean' then def.default=value=='true'
    elseif t=='StringList' then def.list=true
    elseif catalogs[t] then
        local token=value:match('%.(%w+)$') or ({TextAlign='Left',VectorPosAlign='None',FontType='Small'})[t]
        def.default=catalogs[t][token]
    elseif t=='Float' or t=='Integer' or t=='Unit' then def.default=float(tonumber(value) or 0)
    elseif value~='' then def.default=value end
    if method~='' then script[method]=projection(name) end
    fields[#fields+1]=def
end
function script:addVar(v)
    assert(not self.varsMap[v.key],'duplicate variable key')
    self.vars:add(v)
    self.varsMap[v.key]=v
    if not self.index[v.key:lower()] then self.index[v.key:lower()]=v end
    return v
end
local function scalar(node,key,family,default)
    assert(node and key~=nil,'layout parent and key required')
    return setmetatable({parent=node,default=default,key=key,family=family,kind=kinds[family],
        order=1000,loadable=true,ignore=false,mode=modes.IfSet,valueSet=false,percent=false},varMT)
end
XuiScript.XuiDouble={}
function XuiScript.XuiDouble.new(node,key,default)
    return scalar(node,key,'Double',default or 0)
end
XuiScript.XuiFunction={}
function XuiScript.XuiFunction.new(node,key,default)
    return scalar(node,key,'Function',default)
end
local function variable(node,d)
    local factory=XuiScript['Xui'..d.family]
    local v
    if factory then v=factory.new(node,d.key,d.default)
    else v=scalar(node,d.key,d.family,d.default) end
    v.kind,v.mode,v.order,v.loadable,v.ignore=d.kind,d.mode,d.order,d.loadable,d.ignore
    if d.uuid then v.default=getRandomUUID() elseif d.list then v.default=ArrayList.new() end
    if d.children then
        v.parts={}
        for i,k in ipairs(d.children) do v.parts[i]=assert(node[k],'missing unit') end
    end
    if d.family=='Spacing' then
        v.mode=modes.Forbidden
        for _,part in ipairs(v.parts) do part.mode=modes.No end
    end
    if d.name~='' then node[d.name]=v end
    return node:addVar(v)
end
function script:getVar(key) return self.varsMap[key] end
function script:getVars() return self.vars end
function script:addChild(child)
    if self.scriptType~=category.Reference then self.children:add(child) end
end
function script:getChildren() return self.children end
function script:getXuiUUID() return self.xuiUuid end
local serial,identities=0,setmetatable({},{__mode='k'})
local function label(obj,name)
    if not identities[obj] then
        serial=serial+1
        identities[obj]='zombie.scripting.ui.'..name..'@'..string.format('%x',serial)
    end
    return identities[obj]
end
local function display(v)
    if v==nil then return 'null' end
    return tostring(v)
end
function script:toString()
    return 'XuiScript [config='..self:getXuiLayoutName()..', type='..display(self.scriptType)
        ..', class='..display(self:getXuiLuaClass())..', key='..display(self:getXuiKey())
        ..', u='..label(self,'XuiScript')..']'
end
local function logInfo(owner) print(owner:toString()) end
local function logWithInfo(owner,text) print(text) logInfo(owner) end
local function errorWithInfo(owner,text) print('[error] '..text) logInfo(owner) end
local function logging(owner)
    owner.logInfo,owner.logWithInfo,owner.warnWithInfo,owner.errorWithInfo=
        logInfo,logWithInfo,logWithInfo,errorWithInfo
end
logging(script)
function script:getXuiLayoutName() return self.xuiLayoutName or 'null' end
function script:getXuiKey() return self.xuiKey:value() end
function script:getXuiLuaClass() return self.xuiLuaClass:value() end
function script:getXuiStyle() return self.xuiStyle:value() end
function script:getXuiCustomDebug() return self.xuiCustomDebug:value() end
function script:setXuiKey(v) self.xuiKey:setValue(v) return self end
function script:setXuiLuaClass(v) self.xuiLuaClass:setValue(v) return self end
function script:setXuiStyle(v) self.xuiStyle:setValue(v) return self end
function script:getStyle() return self.style end
function script:getDefaultStyle() return self.defaultStyle end
function script:isLayout() return self.scriptType==category.Layout end
function script:isStyle() return self.scriptType==category.Style end
function script:isDefaultStyle() return self.scriptType==category.DefaultStyle end
function script:isAnyStyle() return self:isStyle() or self:isDefaultStyle() end
function script:getScriptType() return self.scriptType end
local function inherit(node,key,parent,kind)
    if node.scriptType==category.Reference or (parent and parent.scriptType~=kind) then return end
    node[key]=parent
    each(node.vars,function(v) v[key]=parent and parent:getVar(v.key) or nil end)
end
function script:setStyle(s) inherit(self,'style',s,category.Style) end
function script:setDefaultStyle(s) inherit(self,'defaultStyle',s,category.DefaultStyle) end
function script:tryToSetDefaultStyle()
    if self:isLayout() then
        local style=M.GetDefaultStyle(self:getXuiLuaClass())
        if style then self:setDefaultStyle(style) end
    end
end

function script:loadVar(key,value,allowNull)
    local v=self.index[key:lower()]
    if v and v.loadable then
        if value~=nil then return v:load(key,value) end
        if allowNull~=false then v:setValue(nil) return true end
    end
    return false
end
local function extra(node,key,t,enabled)
    variable(node,{name=key,key=key,family=t,kind=kinds[t],mode=modes.Forbidden,order=1000,
        loadable=enabled,ignore=true})
    if t=='Boolean' then node[key].default=false end
end
function XuiScript.new(name,alt,class,kind)
    kind=kind or category.Layout
    local node=setmetatable({xuiLayoutName=name,readAltKeys=alt,scriptType=kind,xuiUuid=getRandomUUID(),
        varsMap={},index={},vars=ArrayList.new(),children=ArrayList.new()},nodeMT)
    for _,d in ipairs(fields) do variable(node,d) end
    if class~=nil then node:setXuiLuaClass(class) end
    return node
end
XuiReference={}
function XuiReference.new(name,alt)
    local node=XuiScript.new(name,alt,'Reference',category.Reference)
    extra(node,'layout','String',true)
    extra(node,'dynamic','Boolean',true)
    return node
end
function script:getReferenceLayout() return self.referenceScript end
function script:getLayout() return self.layout end
function script:getDynamic() return self.dynamic end
XuiTableScript={}
function XuiTableScript.new(name,alt,kind)
    local node=XuiScript.new(name,alt,'ISXuiTableLayout',kind)
    node.rows,node.columns,node.cells=ArrayList.new(),ArrayList.new(),ArrayList.new()
    for _,key in ipairs({'xuiCellStyle','xuiRowStyle','xuiColumnStyle'}) do extra(node,key,'String',false) end
    return node
end
function XuiScript.CreateScriptForClass(name,class,alt,kind)
    if class=='Reference' then return XuiReference.new(name,alt) end
    if class=='ISXuiTableLayout' then return XuiTableScript.new(name,alt,kind) end
    return XuiScript.new(name,alt,class,kind)
end
function XuiScript.ReadLuaClassValue(block)
    local value
    properties(block,function(k,v) if not value and k:lower()=='xuiluaclass' then value=v end end)
    return value
end
function script:getCellStyle() return self.xuiCellStyle end
function script:getRowStyle() return self.xuiRowStyle end
function script:getColumnStyle() return self.xuiColumnStyle end
function script:getColumnCount() return self.columns:size() end
function script:getRowCount() return self.rows:size() end
local function at(list,i)
    if i>=0 and i<list:size() then return list:get(i) end
end
function script:getColumn(i) return at(self.columns,i) end
function script:getRow(i) return at(self.rows,i) end
function script:getCell(x,y) return at(self.cells,x+y*self.columns:size()) end
function script:isCellHasLoaded() return self.cellHasLoaded==true end
local function childOf(node,role)
    local element=XuiScript.new(node.xuiLayoutName,node.readAltKeys,'ISXuiTableLayout'..role,category.Layout)
    local style=M.GetStyle(node['xui'..role..'Style']:value())
    if style then element:setStyle(style) end
    element:tryToSetDefaultStyle()
    return element
end
local function subscript(k)
    local index,tail=k:match('^%[([+-]?%d+)%](.*)$')
    return tonumber(index) or -1,tail and trim(tail) or k
end
function script:LoadColumnsRows(block,list)
    properties(block,function(k,v)
        local i,key=subscript(k)
        local part=at(list,i)
        if part then part:loadVar(key,v) end
    end)
end
local function loadTable(node,block)
    local function axis(k)
        if k:lower()=='xuirows' then return node.rows,'Row','height' end
        if k:lower()=='xuicolumns' then return node.columns,'Column','width' end
    end
    properties(block,function(k,v)
        local list,role,size=axis(k)
        if list then
            for _,word in ipairs(split(v)) do
                local item=childOf(node,role)
                item:loadVar(size,word)
                list:add(item)
            end
        end
    end)
    each(block.children,function(child)
        local list,role,size=axis(child.type)
        if not list then return end
        local count=0
        properties(child,function(k) local n=subscript(k) count=math.max(count,n) end)
        while list:size()<count do
            local item=childOf(node,role)
            item[size]:setValue(1,true)
            list:add(item)
        end
        node:LoadColumnsRows(child,list)
    end)
    local count=node.rows:size()*node.columns:size()
    for i=1,count do node.cells:add(childOf(node,'Cell')) end
    if count>0 then
        each(block.children,function(child)
            if child.type:lower()=='xuicell' and child.id then
                local parts=split(child.id)
                if #parts==2 then
                    local x,y=tonumber(parts[1]),tonumber(parts[2])
                    if x and y and x%1==0 and y%1==0 then
                        local cell=node:getCell(x,y)
                        if cell then cell:Load(child) cell.cellHasLoaded=true end
                    end
                end
            end
        end)
    end
end
function script:postLoad()
    local name=(self:getXuiLuaClass() or ''):lower()
    local tableClass=name=='isxuitablelayout' or name=='isxuitablelayoutrow' or name=='isxuitablelayoutcolumn' or name=='isxuitablelayoutcell'
    local panel=name=='ispanel'
    if self.backgroundColor.valueSet then
        if (panel or name=='iscollapsablewindow' or name=='iscollapsablewindowjoypad') and not self.background.valueSet then
            self.background:setValue(true)
        end
        if tableClass and not self.drawBackground.valueSet then self.drawBackground:setValue(true) end
    end
    if self.borderColor.valueSet then
        if panel and not self.background.valueSet then self.background:setValue(true) end
        if tableClass and not self.drawBorder.valueSet then self.drawBorder:setValue(true) end
    end
    if self.cells then
        for _,list in ipairs({self.rows,self.columns,self.cells}) do each(list,function(item) item:postLoad() end) end
    end
end
function script:Load(block)
    if self.scriptType==category.Reference then
        properties(block,function(k,v)
            if self.layout:acceptsKey(k) then self.layout:fromString(v)
            elseif self.dynamic:acceptsKey(k) then self.dynamic:fromString(v) end
        end)
        if not self.dynamic:value() then self.referenceScript=M.GetLayout(self.layout:value()) end
        return
    end
    if self:isLayout() then
        properties(block,function(k,v)
            local field=self.index[k:lower()]
            if field==self.xuiStyle or (field==self.xuiLuaClass and not self.xuiLuaClass:isValueSet())
                or (self.cells and field and (field==self.xuiCellStyle or field==self.xuiColumnStyle or field==self.xuiRowStyle)) then
                field:fromString(v)
            end
        end)
        local named=M.GetStyle(self:getXuiStyle())
        if named then self:setStyle(named) end
        self:tryToSetDefaultStyle()
    end
    properties(block,function(k,v) self:loadVar(k,v) end)
    if self:isLayout() then
        each(block.children,function(child)
            if child.type:lower()=='xui' then
                local item=XuiScript.CreateScriptForClass(self.xuiLayoutName,child.id,self.readAltKeys,self.scriptType)
                item:Load(child)
                self:addChild(item)
            end
        end)
    end
    self:postLoad()
    if self.cells and self:isLayout() then loadTable(self,block) end
end
XuiLayoutScript={}
function XuiLayoutScript.new(kind,group)
    return api.baseScriptObject(kind,setmetatable({scriptType=group,hasParsed=false},layoutMT))
end
function layout:getName() return self.name end
function layout:getScriptType() return self.scriptType end
function layout:Load(name,body)
    self.name,self.body,self.hasParsed=name,body,false
    self:InitLoadPP(name)
    self:LoadCommonBlock(body)
    api.registerScript(self)
end
function layout:preParse()
    self.block=api.scriptParser.parse(self.body).children:get(0)
    self.xuiScript=XuiScript.CreateScriptForClass(self.name,XuiScript.ReadLuaClassValue(self.block),true,self.scriptType)
end
function layout:parseScript()
    if self.hasParsed then return end
    self.hasParsed=true
    self.xuiScript:Load(self.block)
    self.block=nil
end
function layout:getXuiScript() return self.xuiScript end
local combined,skins=ArrayList.new(),{}
local parsed,once=false,false
local function collection(name)
    local group=category[name]
    local kind=ScriptType['Xui'..name]
    local row={list=ArrayList.new(),scripts={},nodes={},kind=kind}
    api.registerScriptType(kind,function() return XuiLayoutScript.new(kind,group) end)
    manager['getXui'..name]=function(_,key) return api.findScript(kind,key) end
    manager['getAllXui'..name..'s']=function() return api.scriptBucketCollection(kind):getAllScripts() end
    M['Get'..name]=function(key) return row.nodes[key] end
    M['Get'..name..'Script']=function(key) return row.scripts[key] end
    M['GetAll'..name..'s']=function() return row.list end
    return row
end
local defaults,styles,layouts=collection('DefaultStyle'),collection('Style'),collection('Layout')
local groups={defaults,styles,layouts}
function M.GetDefaultSkin() return skins.default end
function M.getDefaultSkinName() return 'default' end
function M.GetSkin(key) return skins[key] or skins.default end
function M.GetCombinedScripts() return combined end
function M.setParseOnce(b) once=b end
function M.reset()
    combined:clear()
    for _,g in ipairs(groups) do
        g.list:clear()
        g.scripts,g.nodes={},{}
    end
    for _,skin in pairs(skins) do skin:setInvalidated(true) end
    skins={}
end
function M.ParseScripts()
    if once and parsed then return end
    parsed=true
    M.reset()
    each(manager:getAllXuiColors(),function(data)
        entries(data:getColorMap(),function(name,color)
            local prior=Colors.GetColorInfo(name)
            if prior and prior:getColorSet()==Colors.ColorSet.Game then prior:getColor():set(color)
            elseif not Colors.GetColorByName(name) then Colors.AddGameColor(name,color) end
        end)
    end)
    local targets={[category.DefaultStyle]=defaults,[category.Style]=styles,[category.Layout]=layouts}
    for _,g in ipairs(groups) do
        g.records=api.scriptBucketCollection(g.kind):getAllScripts()
        each(g.records,function(record)
            local name=record:getName()
            if name then g.scripts[name]=record end
            record:preParse()
            local node=record:getXuiScript()
            local target=targets[node:getScriptType()]
            if target then
                target.list:add(node)
                target.nodes[name]=node
            end
        end)
    end
    for _,g in ipairs(groups) do each(g.records,function(record) record:parseScript() end) end
    for _,g in ipairs({layouts,styles,defaults}) do combined:addAll(g.list) end
    api.loadSkins(skins,manager:getAllXuiSkinScripts(),manager:getAllXuiConfigScripts())
end
-- The layout descriptor and the skin use the same parsers. Style keys
-- in a skin are registered explicitly and their case is significant.
local registered={}
local style,skin,info,entity,panel={},{},{},{},{}
local styleMT,skinMT={__index=style},{__index=skin}
local entityMT,panelMT,infoMT={__index=entity},{__index=panel},{__index=info}
local function styleTypes()
    local allowed,families=HashSet.new(),{}
    for _,key in ipairs({'String','StringList','TranslateString','Double','Boolean','FontType','Color','Texture'}) do
        allowed:add(kinds[key])
        families[kinds[key]]=key
    end
    return {ALLOWED_VAR_TYPES=allowed},families
end
local families
XuiLuaStyle,families=styleTypes()
function XuiLuaStyle.Reset() registered={} end
local function addStaticVar(key,kind)
    local family=assert(families[kind],'unknown XUI type')
    local initial
    if family=='Double' then initial=0
    elseif family=='Boolean' then initial=false
    elseif family=='StringList' then initial=ArrayList.new()
    elseif family=='FontType' then initial=catalogs.FontType.Small end
    assert(not registered[key],'duplicate XUI key')
    registered[key]=setmetatable({key=key,kind=kind,family=family,default=initial,
        order=1000,valueSet=false,mode=modes.IfSet,exact=true,ignore=true},varMT)
end
function XuiLuaStyle.ReadConfigs(configs)
    local parsed={}
    each(configs,function(config)
        entries(config:getVarConfigs(),function(kind,keys)
            assert(families[kind],'unsupported XUI type')
            each(keys,function(key)
                assert(not parsed[key] or parsed[key]==kind,'conflicting XUI types for '..key)
                parsed[key]=kind
                if not registered[key] then addStaticVar(key,kind) end
            end)
        end)
    end)
end
function var:copyValuesTo(v)
    v.order,v.valueSet,v.mode=self.order,self.valueSet,self.mode
    v.default,v.stored=self.default,self.stored
    return v
end
function var:copy(owner)
    local v=self:copyValuesTo(setmetatable({key=self.key,family=self.family,parent=owner,
        kind=self.kind,exact=true,ignore=true},varMT))
    if self.family=='Color' and self.stored then v.stored=Color.new(self.stored) end
    return v
end
function XuiLuaStyle.new(class,alias)
    return setmetatable({class=class,alias=alias,vars=ArrayList.new(),map={}},styleMT)
end
function style:getXuiLuaClass() return self.class end
function style:getXuiStyleName() return self.alias end
function style:getVars() return self.vars end
logging(style)
function style:toString()
    return 'XuiLuaStyle [class='..display(self.class)..', styleName='..display(self.alias)
        ..', u='..label(self,'XuiLuaStyle')..']'
end
function style:debugPrint(prefix)
    each(self.vars,function(v)
        print(display(prefix)..'-> '..v:getLuaTableKey()..' = '..v:getValueString())
    end)
end
function style:getVar(key) return self.map[key] end
local function addVar(self,key,v)
    assert(not self.map[key] and v.key==key and not self.vars:contains(v),'duplicate style key')
    self.vars:add(v)
    self.map[key]=v
end
function style:loadVar(key,val)
    local v=self.map[key]
    if not v then
        local base=registered[key]
        if not base or not base:acceptsKey(key) then
            self:logInfo()
            error('unregistered XUI key '..key)
        end
        v=base:copy(self)
        addVar(self,key,v)
    end
    if val==nil then v:setValue(nil) return true end
    return v:load(key,val)
end
function style:copyVarsFrom(parent)
    self.vars:clear()
    self.map={}
    each(parent.vars,function(v) addVar(self,v.key,v:copy(self)) end)
end
local function newEntity()
    return setmetatable({components={}},entityMT)
end
local function getField(obj,key) return obj[key] end
local function accessors(typeTable,keys)
    for field in keys:gmatch('%S+') do
        local key=field:sub(1,1):lower()..field:sub(2)
        typeTable['get'..field]=function(obj) return getField(obj,key) end
    end
end
accessors(panel,'LuaPanelClass XuiStyle Icon ListOrderZ')
accessors(entity,'LuaWindowClass XuiStyle Icon')
function entity:getLuaCanOpenWindow() if self.luaCanOpenWindow then return api.scriptFunction(self.luaCanOpenWindow) end end
function entity:getLuaOpenWindow() if self.luaOpenWindow then return api.scriptFunction(self.luaOpenWindow) end end
function entity:getComponentUiStyle(t) return self.components[t] end
function entity:isComponentEnabled(t)
    local component=self.components[t]
    return component~=nil and component.enabled
end
local function translated(s) if s then return getText(s) end end
function entity:getDisplayName() return translated(self.displayName) end
function entity:getDescription() return translated(self.description) end
function entity:getBuildDescription() return translated(self.buildDescription) end
panel.getDisplayName=entity.getDisplayName
function panel:isEnabled() return self.enabled end
function panel:copy()
    local c=setmetatable({},panelMT)
    for k,v in pairs(self) do c[k]=v end
    return c
end
function entity:copy()
    local c=newEntity()
    for k,v in pairs(self) do if k~='components' then c[k]=v end end
    for k,v in pairs(self.components) do c.components[k]=v:copy() end
    return c
end
local function applyFields(target,data,keys)
    for key in keys:gmatch('%S+') do
        if data[key]~=nil then target[key]=data[key] end
    end
    if data.iconPath then
        target.icon=Texture.trygetTexture(data.iconPath) or target.icon or Texture.getSharedTexture('media/inventory/Question_On.png')
    end
end
function entity:LoadComponentInfo(data)
    entries(data:getComponentUiScriptMap(),function(kind,v)
        local c=self.components[kind] or setmetatable({listOrderZ=0,enabled=true},panelMT)
        self.components[kind]=c
        applyFields(c,v,'luaPanelClass xuiStyle displayName')
        if v:isListOrderZ() then c.listOrderZ=v:getListOrderZ() end
        if v:isEnabledSet() then c.enabled=v:isEnabled() end
    end)
end
function entity:Load(data)
    applyFields(self,data,'luaWindowClass xuiStyle luaCanOpenWindow luaOpenWindow displayName description buildDescription')
    if data:isClearComponents() then self.components={} end
    self:LoadComponentInfo(data)
end
function info:getDefaultStyle() return self.default end
function info:getStyle(name) return self.named[name] end
XuiSkin={Default=M.GetDefaultSkin,getDefaultSkinName=M.getDefaultSkinName}
function XuiSkin.new(name,record)
    return setmetatable({name=name,record=record,imports={},colors={},styles={},
        fallback=newEntity(),entities={},loaded=false,invalid=false},skinMT)
end
function skin:isInvalidated() return self.invalid end
function skin:setInvalidated(b) self.invalid=b end
function skin:getName() return self.name end
function skin:getEntityUiStyle(alias) return self.entities[alias] or self.fallback end
function skin:getEntityDisplayName(alias) return self:getEntityUiStyle(alias):getDisplayName() end
function skin:getComponentUiStyle(alias,kind) return self:getEntityUiStyle(alias):getComponentUiStyle(kind) end
function skin:colorInternal(alias,system,allowNull)
    if not alias then return nil end
    if self.colors[alias] then return self.colors[alias] end
    if system then return Colors.GetColorByName(alias) end
    if not allowNull then return Colors.White end
end
function skin:color(alias) return self:colorInternal(alias,true,true) end
function skin:get(class,alias)
    local group=self.styles[class]
    if not group then return nil end
    if alias==nil then return group:getDefaultStyle() end
    return group:getStyle(alias)
end
function skin:getDefault(class) return self:get(class,nil) end
local function loadStyle(owner,class,group,alias,map)
    local target
    if alias==nil then
        target=group.default or XuiLuaStyle.new(class,'default')
        group.default=target
    else
        target=group.named[alias]
        if not target then
            target=XuiLuaStyle.new(class,alias)
            if group.default then target:copyVarsFrom(group.default) end
            group.named[alias]=target
        end
    end
    target.xuiSkin=owner
    entries(map,function(key,value) target:loadVar(key,value) end)
end
function skin:Load()
    if self.loaded then return end
    self.loaded=true
    local sources={}
    each(self.record:getImports(),function(name)
        local other=assert(skins[name],'unknown imported skin '..name)
        other:Load()
        self.imports[#self.imports+1]=other
        sources[#sources+1]=other.record
    end)
    sources[#sources+1]=self.record
    for _,record in ipairs(sources) do
        entries(record:getColorsScript():getColorMap(),function(k,v) self.colors[k]=v end)
    end
    for _,record in ipairs(sources) do
        self.fallback:Load(record:getDefaultEntityUiScript())
        entries(record:getStyleInfoMap(),function(class,config)
            local group=self.styles[class] or setmetatable({named={}},infoMT)
            self.styles[class]=group
            loadStyle(self,class,group,nil,config:getDefaultStyleBlock())
        end)
    end
    for _,record in ipairs(sources) do
        entries(record:getEntityUiScriptMap(),function(alias,data)
            local view=self.entities[alias] or self.fallback:copy()
            self.entities[alias]=view
            view:Load(data)
        end)
        entries(record:getStyleInfoMap(),function(class,config)
            entries(config:getStyleBlocks(),function(alias,map)
                loadStyle(self,class,self.styles[class],alias,map)
            end)
        end)
    end
end
function api.loadSkins(target,records,configs)
    XuiLuaStyle.Reset()
    XuiLuaStyle.ReadConfigs(configs)
    each(records,function(record)
        if record:getModule():getName()=='Base' then
            local name=record:getScriptObjectName()
            target[name]=XuiSkin.new(name,record)
        end
    end)
    for _,v in pairs(target) do v:Load() end
end
function api.loadLayoutDefinitions(selected)
    for _,key in ipairs({'XuiLayout','XuiStyle','XuiDefaultStyle','XuiSkin','XuiConfig','XuiColor'}) do
        if selected==nil or selected:contains(ScriptType[key]) then M.ParseScripts() return end
    end
end
"#;
