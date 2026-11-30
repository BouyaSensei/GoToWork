function tryParse(s){try{return JSON.parse(s)}catch{return null}}
function findBalancedEnd(s){let depth=0,inStr=false,esc=false;for(let i=0;i<s.length;i++){const c=s[i];if(esc){esc=false;continue}if(c==="\\"){esc=true;continue}if(c==='"'){if(!inStr){inStr=true}else{let j=i+1;while(j<s.length&&/\s/.test(s[j]))j++;const n=s[j];if(n===","||n==="}"||n==="]"||n===":"||j>=s.length)inStr=false}continue}if(inStr)continue;if(c==="{")depth++;else if(c==="}"){depth--;if(depth===0)return i+1}}return null}
function fixSwappedClosers(s){const out=[];let inStr=false,esc=false;const stack=[];let i=0;while(i<s.length){const c=s[i];if(inStr){if(esc)esc=false;else if(c==="\\")esc=true;else if(c==='"')inStr=false;out.push(c);i++;continue}if(c==='"'){inStr=true;out.push(c);i++;continue}if(c==="{"||c==="["){stack.push(c);out.push(c);i++;continue}if(c==="}"||c==="]"){const top=stack[stack.length-1];const matches=(top==="{"&&c==="}")||(top==="["&&c==="]");if(!matches&&top){const closesTop=top==="["?"]":"}";const other=top==="["?"}":"]";if(c===other&&s[i+1]===closesTop){out.push(closesTop);out.push(c);i+=2;stack.pop();if(stack.length)stack.pop();continue}}if(top)stack.pop();out.push(c);i++;continue}out.push(c);i++}return out.join("")}
function repairJson(s){let out="";let inStr=false,esc=false;let i=0;while(i<s.length){const c=s[i];if(!inStr){if(c==='"')inStr=true;out+=c;i++;continue}if(esc){esc=false;out+=c;i++;continue}if(c==="\\"){esc=true;out+=c;i++;continue}if(c==='"'){let j=i+1;while(j<s.length&&/\s/.test(s[j]))j++;const n=s[j];if(n===","||n==="}"||n==="]"||n===":"||j>=s.length){inStr=false;out+='"'}else{out+='\\'+'"'}i++;continue}out+=c;i++}out=out.replace(/,(\s*[}\]])/g,"$1");return fixSwappedClosers(out)}
function closeTruncated(s){let inStr=false,esc=false,strStart=0;const stack=[];for(let i=0;i<s.length;i++){const c=s[i];if(inStr){if(esc)esc=false;else if(c==="\\")esc=true;else if(c==='"')inStr=false;continue}if(c==='"'){inStr=true;strStart=i}else if(c==="{"||c==="[")stack.push(c);else if(c==="}"||c==="]")stack.pop()}let closed=s;if(inStr){let k=strStart-1;while(k>=0&&/\s/.test(s[k]))k--;const colon=k>=0&&s[k]===":";if(stack[stack.length-1]==="{"&&!colon){closed=s.slice(0,k>=0&&s[k]===","?k:strStart).replace(/\s*$/,"")}else closed+='"'}closed=closed.replace(/,\s*"[^"]*"\s*:\s*$/,"").replace(/,\s*$/,"");while(stack.length){closed+=stack.pop()==="{"?"}":"]"}return closed}
function extractJson(raw){const trimmed=raw.trim();const direct=tryParse(trimmed);if(direct&&typeof direct==="object")return direct;const fence=trimmed.match(/```(?:json)?\s*([\s\S]*?)```/i);if(fence){const inner=fence[1].trim();const v=tryParse(inner)||tryParse(repairJson(inner));if(v&&typeof v==="object")return v}const start=trimmed.indexOf("{");if(start<0)return null;const candidate=trimmed.slice(start);const rep=tryParse(repairJson(candidate));if(rep&&typeof rep==="object")return rep;const end=findBalancedEnd(candidate);if(end!=null){const slice=candidate.slice(0,end);const v=tryParse(slice)||tryParse(repairJson(slice));if(v&&typeof v==="object")return v}const closed=tryParse(closeTruncated(repairJson(candidate)))||tryParse(repairJson(closeTruncated(candidate)));if(closed&&typeof closed==="object")return closed;return null}
const cases=[
 '{"verdict":"ok","atsScore":80}',
 '```json\n{"a":1}\n```',
 "Voici le résultat : {\"a\":1} j'espère que ça aide",
 'prefix {"verdict":"un { bloc } ici","nested":{"x":[1,2]}} suffix',
 'aucun objet ici',
 '{"verdict":"le mot "lead" est employé","atsScore":70}',
 '{"verdict":"le mot "lead" est employé","strengths":["x","y"},{"atsScore":80}',
 'blabla {"a":1, "b":[1,2,],} trailing',
 '{"skillGroups":[{"cat":"Frontend","items":["react"]}]}',
]
const out = cases.map(c=>extractJson(c))
console.log(JSON.stringify(out))
module.exports = { extractJson, repairJson, closeTruncated }
global.REF = { extractJson, repairJson, closeTruncated }
