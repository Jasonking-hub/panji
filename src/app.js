
"use strict";
const $ = selector => document.querySelector(selector);
const icons = {
  settings:"M4 7h5m4 0h7M4 17h9m4 0h3M13 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0M17 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0",
  monitor:"M3 4h18v13H3zM8 21h8M12 17v4",
  sun:"M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1",
  moon:"M20 15A9 9 0 0 1 9 3a9.2 9.2 0 1 0 11 12z",
  download:"M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5",
  close:"M6 6l12 12M6 18L18 6", undo:"M9 5L3 11l6 6M3 11h12a6 6 0 0 1 6 6v2",
  list:"M10 6h11M10 12h11M10 18h11M3 5l2 2 2-3M3 12h3M3 18h3",
  trash:"M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7M14 10v7",
  film:"M3 4h18v16H3zM7 4v16M17 4v16M3 9h4M3 15h4M17 9h4M17 15h4M7 12h10",
  map:"M3 4h18v16H3zM11 4v16m0-7h10",
  file:"M14 3H5v18h14V8z M14 3v6h5M8 13h8m-8 4h5",
  box:"M3 7l9-4 9 4v10l-9 4-9-4z M3 7l9 4 9-4m-9 4v10M8 5l9 4",
  layers:"M12 3l10 5-10 5L2 8z M2 12l10 5 10-5M2 16l10 5 10-5",
  shield:"M12 22c6-3 8-6 8-11V6l-8-3-8 3v5c0 5 2 8 8 11z M8.5 12l2.4 2.5 4.8-5.2",
  folder:"M2.5 6a2 2 0 0 1 2-2h5l2.5 3h7.5a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2z M3 10h18",
  copy:"M9 9h11v12H9z M5 16H4V3h11v2",
  refresh:"M20 10a8 8 0 1 0-1 7M20 4v6h-6",
  add:"M12 5v14M5 12h14",
  compare:"M4 8h16l-4-4 M20 16H4l4 4",
  search:"M16 10a6 6 0 1 1-12 0 6 6 0 0 1 12 0z M15 15l6 6",
  next:"M9 6l6 6-6 6", back:"M15 6l-6 6 6 6",
  reveal:"M20 13v7H4V4h7M14 4h6v6M20 4l-9 9",
  disk:"M3 12l3-8h12l3 8v7H3zM3 12h18M7 15.5h1m3 0h1",
  clock:"M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0z M12 7v5l3 2"
};
function icon(name,size=17) {
  return `<svg width="${size}" height="${size}" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" fill="none" aria-hidden="true"><path d="${icons[name]}"/></svg>`;
}
document.querySelectorAll("[data-icon]").forEach(el=>el.insertAdjacentHTML("afterbegin",icon(el.dataset.icon)));
const esc = str => String(str).replace(/[&<>"']/g, c=>({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[c]));
const num = n => n.toLocaleString("zh-CN");
function fmt(n) {
  const u = n ? Math.min(5,Math.floor(Math.log(n)/Math.log(1024))) : 0;
  const value = n/1024**u;
  return value.toFixed(u===0 ? 0 : value>=100 ? 1 : 2)+" "+["B","KiB","MiB","GiB","TiB","PiB"][u];
}
function diff(n,old) {
  if (old==null || n===old) return "";
  return `<span class="delta ${n>old?"up":"down"}" title="相对上次扫描">${n>old?"+":"−"}${fmt(Math.abs(n-old))}</span>`;
}
const send = (action,args={}) => window.ipc.postMessage(JSON.stringify({action,...args}));
const names = {tree:"空间分布",files:"大文件",cache:"工程缓存",frames:"连续图片",dups:"重复文件"};
const colors = ["#3066d6","#078576","#7158c3","#c56826","#347da8","#a34b80","#4d6395","#477969","#735392","#a56447","#5f778f","#577bc2"];
let stats, listing, recent=[], mode="tree", id=0, page=0, checking=false, threshold;
let toastTimer, filterTimer, serial=0;
const minBytes = () => +$("#min").value*1048576;
function toast(text) {
  clearTimeout(toastTimer);
  $("#toast").textContent=text;
  $("#toast").hidden=false;
  toastTimer=setTimeout(()=>$("#toast").hidden=true,3800);
}
function copy(text) {
  const area = document.createElement("textarea");
  area.style.position="fixed";
  area.style.left="-5000px";
  area.value=text;
  ($("dialog[open]")||document.body).append(area);
  area.select();
  const ok=document.execCommand("copy");
  if ($("#review").open) {
    $("#reviewError").textContent=ok?"清单已复制":"未能复制清单";
    $("#reviewError").hidden=false;
  } else toast(ok?"路径已复制":"未能复制路径");
  area.remove();
}
function request() {
  closeMenu();
  clearTimeout(filterTimer);
  $("#tip").hidden=true;
  send("page",{serial:++serial,mode,id,page,min:minBytes(),search:$("#search").value});
}
function go(next,folder=0) {
  if (!stats) return send("pick");
  mode=next;
  id=folder;
  page=0;
  $("#search").value="";
  $("#search").placeholder=mode==="tree"?"筛选当前目录":"搜索文件名或路径";
  $("#min").hidden=mode!=="dups" && mode!=="files";
  $("#min").options[0].hidden=mode==="dups";
  $("#min").value=mode==="dups" ? String(threshold??10) : "0";
  $('[data-cmd="check"]').hidden=mode!=="dups";
  document.querySelectorAll("[data-mode]").forEach(b=>b.classList.toggle("active",b.dataset.mode===mode));
  request();
}
function receive(kind,d) {
  const modal=$("#progress");
  switch(kind) {
    case "update": return updateStatus(d);
    case "preferenceError": $("#themeError").textContent=d;return;
    case "preview": return showPreview(d);
    case "completed": return outcome(d);
    case "recent":
      recent=d;
      $("#history").hidden=!d.length;
      $("#recent").innerHTML=d.map((p,i)=>`<button data-recent="${i}" title="${esc(p)}">${icon("clock",15)}<span>${esc(p.split("\\").filter(Boolean).pop()||p)}</span></button>`).join("");
      break;
    case "busy":
      closeMenu();
      checking=!!d.check;
      $("#job").textContent=d.job||(checking?"正在逐个比对文件内容":"正在统计文件大小");
      $("#jobPath").textContent=d.job?"请等待 Windows 完成操作。":d.path||"筛选大小相同的文件…";
      control("cancel").hidden=!!d.job;
      $("#amount").textContent="准备中…";
      $("progress").removeAttribute("value");
      modal.showModal();
      break;
    case "progress":
      $("#jobPath").textContent=d.path;
      if (checking) {
        $("progress").value=d.bytes ? d.n/d.bytes : 0;
        $("#amount").textContent=fmt(d.n)+" / "+fmt(d.bytes);
      } else {
        $("#amount").textContent=num(d.n)+" 个文件 · "+fmt(d.bytes);
      }
      break;
    case "cancelled":
    case "error":
      modal.close();
      if ($("#review").open) {
        $("#reviewError").textContent=d;
        $("#reviewError").hidden=false;
        break;
      }
      toast(kind==="cancelled"?"已取消，保留原结果":d);
      break;
    case "scanned": {
      modal.close();
      if ($("#review").open) $("#review").close();
      selected.clear();
      syncSelection();
      control("basket").hidden=false;
      const refresh=stats?.path===d.stats.path;
      stats=d.stats;
      threshold=undefined;
      $("#welcome").hidden=true;
      $("#results").hidden=false;
      $("#rootPath").textContent=stats.path;
      $("#location").title=stats.path+" · 在资源管理器中打开";
      $('[data-cmd="rootCopy"]').hidden=$('[data-cmd="refresh"]').hidden=false;
      $("#notice").hidden=!stats.skipped;
      $("#notice").textContent=`跳过 ${num(stats.skipped)} 项`;
      $("#cacheCount").textContent=stats.caches||"";
      const {free,total}=d.disk;
      $("#drive").hidden=!total;
      const drive=stats.path.match(/^[A-Za-z]:/)?.[0]||"磁盘";
      $("#drive").innerHTML=`<b>${icon("disk")}${drive} 可用空间</b><div class="track"><i style="width:${(1-free/total)*100}%"></i></div>${fmt(free)} / ${fmt(total)}`;
      go(refresh?mode:"tree",d.restore||0);
      if (refresh && !$("#outcome").open) toast("扫描完成，变化量相对上次扫描");
      break;
    }
    case "checked":
      modal.close();
      threshold=+$("#min").value;
      page=0;
      request();
      break;
    case "page":
      if (d.serial===serial && d.page) {listing=d.page;render();}
      break;
  }
}
function render() {
  const d=listing, tree=mode==="tree", duplicate=mode==="dups";
  const pending=duplicate && (d.pending || threshold!==+$("#min").value);
  const folder=tree&&id?d.crumbs.at(-1):null;
  const [value,unit]=fmt(folder?folder.size:stats.size).split(" ");
  const change=folder?diff(folder.size,folder.before):diff(stats.size,stats.before);
  const info=folder ? `<span>${num(folder.count)} 个文件</span><span>占扫描目录 ${(100*folder.size/(stats.size||1)).toFixed(1)}%</span>` :
    `<span>${num(stats.files)} 个文件</span><span>${num(stats.dirs)} 个文件夹</span>`;
  $("#metrics").innerHTML=`<b>${value}<small>${unit}</small></b>${change}${info}`;
  $("#crumbs").innerHTML=tree ? d.crumbs.map((r,i)=>`<button data-dir="${r.id}" title="${esc(r.path)}">${i?"":icon("map",18)}<span>${esc(r.name)}</span></button>`).join(icon("next",13)) : `<strong>${names[mode]}</strong>`;
  $("#crumbs").scrollLeft=$("#crumbs").scrollWidth;
  $("#hint").hidden=tree||mode==="files";
  if (mode==="cache") $("#hint").textContent=`识别到 ${fmt(stats.cache)} 工程缓存和依赖。它们可能包含构建产物或本地改动，请先核实用途。`;
  if (mode==="frames") $("#hint").textContent=`共 ${num(d.frames)} 张图片。按同目录、同前缀和扩展名，连续编号至少 24 张归组。点击查看所在文件夹。`;
  if (duplicate) {
    $("#hint").textContent=pending?"仅比对达到所选大小的文件。先按大小分组，再读取完整内容，跳过硬链接和发生变化的文件。":
      `${d.total} 组内容相同，每组扣除一份后共 ${fmt(d.size)}。不同工程可能各需一份。跳过 ${d.linked} 个硬链接、${d.skipped} 个不可读或已变化的文件。`;
    const b=$('[data-cmd="check"]');
    b.innerHTML=icon("compare")+(pending?"开始比对":"重新比对");
  }
  $(".search").hidden=pending;
  control("ue").hidden=mode!=="cache"||!d.rows.some(r=>r.selectable&&r.label.startsWith("UE "));
  drawMap();
  const columns=$("#columns");
  columns.hidden=pending||!d.total||duplicate;
  columns.className="row cols "+(tree?"":mode==="cache"||mode==="frames"?"wide":"file");
  const middle=tree?"<span>文件数</span><span>所占比例</span>":mode==="cache"?"<span>用途</span>":mode==="frames"?"<span>图片数</span>":"";
  columns.innerHTML=`<span>名称</span>${middle}<span>大小 ↓</span><span class="end">操作</span>`;
  let html;
  if (pending || !d.total) {
    const message=pending?"选好最小文件大小后，点击「开始比对」":$("#search").value?"没有匹配项，试试其他名称":({
      tree:"这个目录下没有可统计的内容",cache:"未识别到受支持的工程缓存",frames:"没有发现连续编号的图片组",files:"没有符合大小条件的文件",dups:"此范围内未发现相同内容"
    })[mode];
    html=`<div class="empty">${icon(duplicate?"layers":"folder",32)}<p>${message}</p></div>`;
  } else if (duplicate) {
    html=d.rows.map(g=>`<div class="group">${g.length} 份 · 每份 ${fmt(g[0].size)} · 重复部分 ${fmt((g.length-1)*g[0].size)}</div>`+g.map(row).join("")).join("");
  } else html=d.rows.map(row).join("");
  $("#rows").innerHTML=html;
  $("#rows").scrollTop=0;
  $("#total").textContent=pending?"按需读取文件内容":duplicate?"按重复部分大小排序 · 内容比对使用 BLAKE3":
     `${num(d.total)} 项  ·  ${fmt(d.size)}  ·  ${tree?"点击文件夹进入，点击文件定位":"按文件逻辑大小统计"}`;
  const pages=pending?0:Math.ceil(d.total/d.limit);
  $("#pagination").innerHTML=pages>1?`<button class="icon" data-cmd="prev" title="上一页" ${page===0?"disabled":""}>${icon("back")}</button>${page+1} / ${pages}<button class="icon" data-cmd="next" title="下一页" ${page+1>=pages?"disabled":""}>${icon("next")}</button>`:"";
}
function row(r,i) {
  const tree=mode==="tree", cache=mode==="cache"||mode==="frames";
  const percent=listing.folderSize?r.size/listing.folderSize*100:0;
  const color=tree && !page && i<colors.length?colors[i]:"#7287a3";
  const sub=tree?"":`<span class="sub">${esc(r.path)}</span>`;
  const middle=tree?`<span>${r.dir?num(r.count):"—"}</span><span class="percent"><span class="bar"><i style="width:${percent}%"></i></span><em>${percent>0&&percent<.1?"&lt;0.1":percent.toFixed(1)}%</em></span>`:cache?`<span>${r.label??num(r.count)}</span>`:"";
  const box=r.selectable?`<input type="checkbox" data-choice="${keyOf(r)}" ${selected.has(keyOf(r))?"checked":""} aria-label="勾选 ${esc(r.name)}" title="加入清理清单">`:"";
  const keep=mode==="dups"?'<button class="keep" data-cmd="keep" title="仅勾选本组其他可清理文件">保留此份</button>':"";
  return `<div class="row item ${tree?"":cache?"wide":"file"}" data-id="${r.id}" data-key="${keyOf(r)}" style="--color:${color}">
    <div class="first">${box}<button class="entry" title="${esc(r.path)}">${icon(r.dir?"folder":"file",18)}<div><span class="name">${esc(r.name)}</span>${sub}</div></button>${keep}</div>
    ${middle}<span class="size" title="${num(r.size)} 字节">${fmt(r.size)}${r.size!==r.before&&r.before!=null?"<br>"+diff(r.size,r.before):""}</span>
    <span class="actions"><button class="icon" title="复制完整路径" data-cmd="copy">${icon("copy",15)}</button>
    <button class="icon" title="在资源管理器中定位" data-cmd="reveal">${icon("reveal",16)}</button></span></div>`;
}
// Partition along the longest edge, keeping exact area ratios.
function drawMap() {
  const map=$("#map"), d=listing;
  map.hidden=mode!=="tree" || !d?.size || page>0 || d.total<2 || d.rows[0].size/d.size<=.014;
  if (map.hidden) return;
  const items=d.rows.slice(0,colors.length).filter(r=>r.size/d.size>.014);
  const rest=d.size-items.reduce((s,r)=>s+r.size,0);
  if (rest) items.push({size:rest,name:`其余 ${d.total-items.length} 项`});
  let html="";
  function split(list,sum,x,y,w,h) {
    if (list.length===1) {
      const r=list[0],other=r.id==null;
      const small=w<148||h<85;
      const cls=small?"small":w>215&&h>125?"major":"";
      const enough=w>58&&h>34;
      const detail=`${r.name}\n${fmt(r.size)}  ·  ${(100*r.size/d.size).toFixed(2)}%`;
      html+=`<button class="block ${cls} ${other?"rest":""}" style="left:${x}px;top:${y}px;width:${w}px;height:${h}px;--color:${colors[items.indexOf(r)]}"
        ${other?'tabindex="-1"':`data-id="${r.id}"`} data-tip="${esc(detail)}" aria-label="${esc(detail)}">
        ${enough?`<strong>${esc(other&&w<105?"其余":r.name)}</strong>`:""}${w>79&&h>58?`<span>${fmt(r.size)}</span>`:""}</button>`;
      return;
    }
    let i=1, a=list[0].size;
    while(i<list.length-1 && Math.abs(a+list[i].size-sum/2)<Math.abs(a-sum/2)) a+=list[i++].size;
    const dx=w>=h?w*a/sum:0,dy=w>=h?0:h*a/sum;
    split(list.slice(0,i),a,x,y,dx||w,dy||h);
    split(list.slice(i),sum-a,x+dx,y+dy,w-dx,h-dy);
  }
  split(items,d.size,0,0,map.clientWidth,map.clientHeight);
  map.innerHTML=html;
}
new ResizeObserver(drawMap).observe($("#map"));
function record(item) {
  const {id,key}=item.dataset;
  return listing.rows?.flat().find(r=>key?keyOf(r)===key:r.id===+id);
}
function cancel() {
  if (control("cancel").hidden) return;
  send("cancel");
  $("#amount").textContent="正在取消…";
}
document.addEventListener("click",event=>{
  if (event.target.matches("input")) return;
  const target=event.target.closest("button,[data-id]");
  if (!target) return;
  if (target.dataset.remove) {
    selected.delete(target.dataset.remove);
    syncSelection();
    return editList();
  }
  const {cmd,dir,recent:idx,mode:next}=target.dataset;
  const item=target.closest("[data-id]");
  const r=item?record(item):null;
  if (next) return go(next);
  if (dir!=null) return go("tree",+dir);
  if (idx!=null) return send("scan",{path:recent[idx]});
  if (!cmd && r) return r.dir?go("tree",r.id):send("reveal",{id:r.id});
  switch(cmd) {
    case "settings": return $("#settings").showModal();
    case "dismiss": return $("#settings").close();
    case "later": $("#updateBanner").hidden=true;return;
    case "updates": return send("updates");
    case "install": return send("install");
    case "unselect": selected.clear();return syncSelection();
    case "basket": case "edit": return editList();
    case "quick": editList();return prepare();
    case "prepare": return prepare();
    case "findCache": case "findFiles": $("#review").close();return go(cmd==="findCache"?"cache":"files");
    case "listCopy": return copy(preview.rows.map(r=>r.path+"\t"+r.size+" B").join("\r\n"));
    case "back": $("#review").close();return send("discard");
    case "commit":
      if (!preview||!$("#checked").checked||target.disabled) return;
      target.disabled=true;
      $("#review").close();
      return send("commit");
    case "done": return $("#outcome").close();
    case "undo": $("#outcome").close();return send("undo");
    case "bin": return send("bin");
    case "ue":
      listing.rows.filter(r=>r.selectable&&r.label.startsWith("UE ")).forEach(r=>selected.set(keyOf(r),r));
      return syncSelection();
    case "keep": {
      const group=listing.rows.find(g=>g.some(f=>f.id===r.id));
      for (const f of group) {
        if (f.id===r.id) selected.delete(keyOf(f));
        else if (f.selectable) selected.set(keyOf(f),f);
      }
      syncSelection();
      return toast("已勾选其他可清理副本，请在清单中核对");
    }
    case "pick": return send("pick");
    case "open": return stats?send("reveal",{id:0}):send("pick");
    case "rootCopy": return copy(stats.path);
    case "clear": return send("clear");
    case "refresh": return send("scan",{path:stats.path});
    case "check":
      if (selected.size && threshold!=null) return toast("重新比对前，请先处理清单或取消勾选，以保留当前副本保护。");
      return send("check",{min:minBytes()});
    case "copy": return copy(r.path);
    case "reveal": return send("reveal",{id:r.id});
    case "cancel": return cancel();
    case "prev": page--;return request();
    case "next": page++;return request();
    case "notes":
      $("#issues").innerHTML=stats.notes.map(s=>`<div>${esc(s)}</div>`).join("");
      return $("#notes").showModal();
    case "close": return $("#notes").close();
  }
});
document.addEventListener("pointerover",e=>{
  const item=e.target.closest("[data-id]");
  if (item) document.querySelectorAll(`[data-id="${item.dataset.id}"]`).forEach(el=>el.classList.add("highlight"));
});
document.addEventListener("pointerout",e=>{
  document.querySelectorAll(".highlight").forEach(el=>el.classList.remove("highlight"));
  $("#tip").hidden=true;
});
$("#map").addEventListener("pointermove",e=>{
  const block=e.target.closest("[data-tip]");
  if (!block) return;
  const tip=$("#tip");
  tip.textContent=block.dataset.tip;
  tip.hidden=false;
  tip.style.left=Math.min(innerWidth-tip.offsetWidth-12,e.clientX+15)+"px";
  tip.style.top=Math.min(innerHeight-tip.offsetHeight-12,e.clientY+15)+"px";
});
$("#manual").onsubmit=e=>{
  e.preventDefault();
  const path=$("#manualPath").value.trim().replace(/^"|"$/g,"");
  if (path) send("scan",{path});
};
$("#min").onchange=()=>{page=0;request();};
$("#search").oninput=()=>{
  clearTimeout(filterTimer);
  page=0;
  filterTimer=setTimeout(request,130);
};
$("#progress").oncancel=e=>{e.preventDefault();cancel();};
document.addEventListener("keydown",e=>{
  const key=e.key.toLowerCase();
  if (key==="f5" || (e.ctrlKey && key==="r")) {
    e.preventDefault();
    if (stats&&!$("dialog[open]")) send("scan",{path:stats.path});
  }
  if ($("dialog[open]")||!menu.hidden) return;
  if (e.ctrlKey && key==="o") {e.preventDefault();send("pick");}
  if (e.ctrlKey && key==="f") {e.preventDefault();$("#search").focus();$("#search").select();}
  if (key==="backspace" && e.target.tagName!=="INPUT" && mode==="tree" && id) {
    e.preventDefault();
    go("tree",listing.crumbs.at(-2).id);
  }
});
const selected=new Map();
const keyOf=r=>r.sequence==null?"i"+r.id:"s"+r.sequence;
const control=cmd=>$('[data-cmd="'+cmd+'"]');
let preview=null, singlePreview=false;
function syncSelection() {
  const total=[...selected.values()].reduce((sum,r)=>sum+r.size,0);
  $("#badge").textContent=selected.size;
  $("#selection").hidden=!selected.size;
  $("#estimate").textContent=`已选 ${num(selected.size)} 项 · 约 ${fmt(total)}`;
  document.querySelectorAll("[data-choice]").forEach(box=>box.checked=selected.has(box.dataset.choice));
}
function editList() {
  singlePreview=false;
  const empty=selected.size===0;
  preview=null;
  send("discard");
  $("#reviewTitle").textContent=`清理清单 · ${selected.size} 项`;
  $("#reviewInfo").textContent=empty?"先在列表左侧勾选文件、缓存或连续图片。普通文件夹可右键单独删除。":"核对时会展开连续图片，并合并重复选择。清单只保留到下一次扫描。";
  $("#reviewRows").innerHTML=empty?`<div class="empty"><button class="soft" data-cmd="findCache">查看工程缓存</button><button class="soft" data-cmd="findFiles">查看大文件</button></div>`:
    [...selected].map(([key,r])=>`<div class="reviewItem"><div><small>${esc(r.name)}${r.dir?" · "+num(r.count)+" 个文件":""}</small>${esc(r.path)}</div>
    <strong>${fmt(r.size)}</strong><button class="icon" data-remove="${key}" title="从清单移除">${icon("close")}</button></div>`).join("");
  $("#reviewError").hidden=$("#confirmation").hidden=control("edit").hidden=control("commit").hidden=control("listCopy").hidden=true;
  control("prepare").hidden=empty;
  if (!$("#review").open) $("#review").showModal();
}
function prepare(items=[...selected.values()]) {
  if (!items.length) return;
  const picks=items.map(r=>({id:r.sequence??r.id,frames:r.sequence!=null}));
  send("preview",{picks});
}
function showPreview(data) {
  preview=data;
  $("#reviewTitle").textContent=singlePreview?"确认删除":"确认清理范围";
  $("#reviewInfo").textContent=`${num(data.rows.length)} 个回收项目 · 含 ${num(data.count)} 个文件 · ${fmt(data.bytes)}（逻辑大小）`;
  $("#reviewRows").innerHTML=data.rows.map(r=>`<div class="reviewItem"><div>${r.label?`<small>${esc(r.label)} · 整个目录 · ${num(r.count)} 个文件</small>`:""}${esc(r.path)}</div><strong>${fmt(r.size)}</strong></div>`).join("");
  $("#reviewRows").scrollTop=0;
  $("#reviewError").hidden=control("prepare").hidden=true;
  $("#confirmation").hidden=control("commit").hidden=control("listCopy").hidden=false;
  control("edit").hidden=singlePreview;
  $("#checked").checked=false;
  control("commit").disabled=true;
  if (!$("#review").open) $("#review").showModal();
}
function outcome(d) {
  const failed=!!d.error, restored=!!d.restored;
  $("#progress").close();
  selected.clear();
  syncSelection();
  document.querySelectorAll('[data-cmd="undo"]').forEach(b=>b.hidden=!d.undo);
  $("#outcomeTitle").textContent=failed?"操作未全部完成":restored?"已还原到原位置":"已移入回收站";
  $("#outcomeInfo").textContent=failed?
    `${restored?"若原位置存在同名项目，盘迹会停止还原。":"部分项目可能已经移入回收站。"}请核对刷新结果和系统回收站。\n${d.error}`:
    restored?"已恢复上一次清理的项目。请在刷新后的目录中查看。":
    `本次已回收 ${preview?.count??0} 个文件，共 ${fmt(preview?.bytes??0)}。可在关闭窗口或再次清理前撤销。\n需要释放空间时，在回收站中核对并处理相应项目。`;
  preview=null;
  $("#outcome").showModal();
}
$("#checked").onchange=()=>control("commit").disabled=!$("#checked").checked;
$("#review").oncancel=()=>send("discard");
$("#rows").addEventListener("change",e=>{
  const box=e.target;
  if (!box.dataset.choice) return;
  const r=listing.rows.flat().find(row=>keyOf(row)===box.dataset.choice);
  if (box.checked) selected.set(keyOf(r),r);
  else selected.delete(keyOf(r));
  syncSelection();
});
const menu=$("#context");
let contextItem;
function closeMenu() {
  menu.hidden=true;
  contextItem=null;
}
document.addEventListener("contextmenu",e=>{
  closeMenu();
  if (e.target.matches("input:not([type=checkbox]):not([type=radio])")) return;
  e.preventDefault();
  const item=e.target.closest("[data-id]");
  if (!item || $("dialog[open]")) return;
  const r=record(item);
  if (!r) return;
  contextItem=r;
  $("#tip").hidden=true;
  $("#contextName").textContent=r.name;
  $('[data-menu=enter]').hidden=!r.dir;
  $('[data-menu=select]').hidden=!r.selectable;
  $('[data-menu=select] span').textContent=selected.has(keyOf(r))?"移出清理清单":"加入清理清单";
  const remove=$('[data-menu=delete]');
  remove.disabled=!r.selectable&&!r.folderDeletable;
  remove.querySelector("span").textContent=remove.disabled?"受保护，无法删除":r.sequence!=null?"删除这组图片…":"删除…";
  menu.hidden=false;
  menu.style.left=Math.max(6,Math.min(e.clientX,innerWidth-menu.offsetWidth-6))+"px";
  menu.style.top=Math.max(6,Math.min(e.clientY,innerHeight-menu.offsetHeight-6))+"px";
  menu.querySelector("button:not([hidden])").focus({preventScroll:true});
});
menu.onclick=e=>{
  const button=e.target.closest("[data-menu]"), r=contextItem;
  if (!button || button.disabled || !r) return;
  closeMenu();
  switch(button.dataset.menu) {
    case "enter": return go("tree",r.id);
    case "reveal": return send("reveal",{id:r.id});
    case "copy": return copy(r.path);
    case "select":
      if (selected.has(keyOf(r))) selected.delete(keyOf(r));
      else selected.set(keyOf(r),r);
      return syncSelection();
    case "delete":
      singlePreview=true;
      preview=null;
      if (r.folderDeletable) return send("folder",{id:r.id});
      return prepare([r]);
  }
};
menu.onkeydown=e=>{
  if (["Escape","Tab"].includes(e.key)) return closeMenu();
  if (!["ArrowDown","ArrowUp"].includes(e.key)) return;
  e.preventDefault();
  const buttons=[...menu.querySelectorAll("button:not([hidden]):enabled")];
  buttons[(buttons.indexOf(e.target)+(e.key==="ArrowDown"?1:-1)+buttons.length)%buttons.length].focus();
};
document.addEventListener("pointerdown",e=>{if (!menu.contains(e.target)) closeMenu();});
document.addEventListener("scroll",closeMenu,true);
window.addEventListener("blur",closeMenu);
window.addEventListener("resize",closeMenu);

for (const radio of document.querySelectorAll("[name=theme]")) {
  radio.checked=radio.value===document.documentElement.dataset.preference;
  radio.onchange=()=>{
    $("#themeError").textContent="";
    applyTheme(radio.value);
    send("theme",{theme:radio.value});
  };
}
let notifiedVersion;
function updateStatus({state,version,size,error}) {
  const checking=state==="checking", installing=state==="installing", available=state==="available";
  const info=$("#updateInfo");
  info.textContent=error || (available?`发现新版本 v${version} · ${fmt(size)}`:
    checking?"正在检查更新…":installing?"正在下载并校验，完成后自动重启…":"已是最新版本");
  info.classList.toggle("error",!!error);
  control("updates").disabled=checking||installing;
  control("install").hidden=$("#restartNote").hidden=!available;
  control("dismiss").disabled=installing;
  $("#settings").oncancel=e=>{if(installing)e.preventDefault();};
  if (checking || installing) return;
  $("#updateBadge").hidden=!available;
  if (!available) $("#updateBanner").hidden=true;
  else if (version!==notifiedVersion) {
    $("#newVersion").textContent="盘迹 v"+version+" 可用";
    $("#updateBanner").hidden=false;
    notifiedVersion=version;
  }
}
send("ready");
setTimeout(()=>send("updates"),1500);
setInterval(()=>send("updates"),6*60*60*1000);
