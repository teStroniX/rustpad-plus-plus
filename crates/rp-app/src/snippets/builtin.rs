//! Hazır kalıplar: diller, adlar ve metinler. Girinti sekmeyle yazılır.
type Group = (&'static [&'static str], &'static [(&'static str, &'static str)]);

pub const GROUPS: &[Group] = &[
    (
        &["SQL"],
        &[
            ("sel", "SELECT ${1:*}\nFROM ${2:table}\nWHERE ${3:condition};$0"),
            (
                "ins",
                "INSERT INTO ${1:table} (${2:columns})\nVALUES (${3:values});$0",
            ),
            (
                "upd",
                "UPDATE ${1:table}\nSET ${2:column} = ${3:value}\nWHERE ${4:condition};$0",
            ),
            ("del", "DELETE FROM ${1:table}\nWHERE ${2:condition};$0"),
            ("join", "INNER JOIN ${1:table} ${2:t} ON ${2:t}.${3:id} = $0"),
            ("ljoin", "LEFT JOIN ${1:table} ${2:t} ON ${2:t}.${3:id} = $0"),
            (
                "grp",
                "SELECT ${1:column}, COUNT(*)\nFROM ${2:table}\nGROUP BY ${1:column}\nORDER BY COUNT(*) DESC;$0",
            ),
            (
                "cte",
                "WITH ${1:name} AS (\n\t${2:SELECT 1}\n)\nSELECT *\nFROM ${1:name};$0",
            ),
            (
                "case",
                "CASE\n\tWHEN ${1:condition} THEN ${2:value}\n\tELSE ${3:NULL}\nEND$0",
            ),
            (
                "tran",
                "BEGIN TRANSACTION;\n\n${1:-- changes}\n\n-- COMMIT;\nROLLBACK;$0",
            ),
        ],
    ),
    (
        &["C#"],
        &[
            ("cls", "public class ${1:Name}\n{\n\t$0\n}"),
            ("prop", "public ${1:string} ${2:Name} { get; set; }$0"),
            ("ctor", "public ${1:Name}(${2})\n{\n\t$0\n}"),
            ("cw", "Console.WriteLine(${1});$0"),
            ("fore", "foreach (var ${1:item} in ${2:items})\n{\n\t$0\n}"),
            (
                "for",
                "for (var ${1:i} = 0; ${1:i} < ${2:count}; ${1:i}++)\n{\n\t$0\n}",
            ),
            ("if", "if (${1:condition})\n{\n\t$0\n}"),
            (
                "try",
                "try\n{\n\t${1}\n}\ncatch (${2:Exception} ex)\n{\n\t${3:throw;}\n}$0",
            ),
            (
                "async",
                "public async Task${1:<string>} ${2:Name}Async(${3})\n{\n\t$0\n}",
            ),
        ],
    ),
    (
        &[
            "JavaScript",
            "TypeScript",
            "TypeScript JSX",
            "Vue Component",
            "Svelte",
        ],
        &[
            ("log", "console.log(${1});$0"),
            ("fn", "function ${1:name}(${2}) {\n\t$0\n}"),
            ("afn", "const ${1:name} = (${2}) => {\n\t$0\n};"),
            (
                "for",
                "for (let ${1:i} = 0; ${1:i} < ${2:count}; ${1:i}++) {\n\t$0\n}",
            ),
            ("fore", "for (const ${1:item} of ${2:items}) {\n\t$0\n}"),
            ("if", "if (${1:condition}) {\n\t$0\n}"),
            ("try", "try {\n\t${1}\n} catch (${2:error}) {\n\t$0\n}"),
            (
                "fetch",
                "const ${1:response} = await fetch(${2:url});\nconst ${3:data} = await ${1:response}.json();$0",
            ),
            ("imp", "import { ${2} } from '${1:module}';$0"),
        ],
    ),
    (
        &["TypeScript", "TypeScript JSX"],
        &[("int", "interface ${1:Name} {\n\t${2:id}: ${3:string};$0\n}")],
    ),
    (
        &["Python"],
        &[
            ("def", "def ${1:name}(${2}):\n\t${0:pass}"),
            (
                "cls",
                "class ${1:Name}:\n\tdef __init__(self, ${2:value}):\n\t\tself.${2:value} = ${2:value}$0",
            ),
            ("main", "if __name__ == \"__main__\":\n\t${1:main()}$0"),
            ("for", "for ${1:item} in ${2:items}:\n\t$0"),
            ("if", "if ${1:condition}:\n\t$0"),
            (
                "try",
                "try:\n\t${1:pass}\nexcept ${2:Exception} as ${3:error}:\n\t${0:raise}",
            ),
            (
                "with",
                "with open(${1:path}, encoding=\"utf-8\") as ${2:file}:\n\t$0",
            ),
        ],
    ),
    (
        &["Rust"],
        &[
            ("fn", "fn ${1:name}(${2}) {\n\t$0\n}"),
            ("pfn", "pub fn ${1:name}(${2}) -> ${3:Result<()>} {\n\t$0\n}"),
            ("st", "struct ${1:Name} {\n\t${2:field}: ${3:String},$0\n}"),
            ("en", "enum ${1:Name} {\n\t${2:Variant},$0\n}"),
            ("impl", "impl ${1:Name} {\n\t$0\n}"),
            ("match", "match ${1:value} {\n\t${2:_} => ${3:todo!()},$0\n}"),
            ("for", "for ${1:item} in ${2:items} {\n\t$0\n}"),
            ("if", "if ${1:condition} {\n\t$0\n}"),
            ("iflet", "if let Some(${1:value}) = ${2:option} {\n\t$0\n}"),
            (
                "test",
                "#[test]\nfn ${1:name}() {\n\tassert_eq!(${2:left}, ${3:right});$0\n}",
            ),
        ],
    ),
    (
        &["Go"],
        &[
            ("fn", "func ${1:name}(${2}) ${3:error} {\n\t$0\n}"),
            ("iferr", "if err != nil {\n\treturn ${1:err}\n}$0"),
            ("for", "for ${1:i} := 0; ${1:i} < ${2:n}; ${1:i}++ {\n\t$0\n}"),
            ("fore", "for ${1:_}, ${2:item} := range ${3:items} {\n\t$0\n}"),
            ("st", "type ${1:Name} struct {\n\t${2:Field} ${3:string}$0\n}"),
        ],
    ),
    (
        &["Java"],
        &[
            ("cls", "public class ${1:Name} {\n\t$0\n}"),
            ("main", "public static void main(String[] ${1:args}) {\n\t$0\n}"),
            ("sout", "System.out.println(${1});$0"),
            (
                "for",
                "for (int ${1:i} = 0; ${1:i} < ${2:count}; ${1:i}++) {\n\t$0\n}",
            ),
            ("fore", "for (${1:var} ${2:item} : ${3:items}) {\n\t$0\n}"),
            ("if", "if (${1:condition}) {\n\t$0\n}"),
            ("try", "try {\n\t${1}\n} catch (${2:Exception} e) {\n\t$0\n}"),
        ],
    ),
    (
        &["PowerShell"],
        &[
            (
                "fn",
                "function ${1:Get-Name} {\n\tparam([${2:string}]\\$${3:Name})\n\t$0\n}",
            ),
            ("fore", "foreach (\\$${1:item} in \\$${2:items}) {\n\t$0\n}"),
            ("if", "if (${1:condition}) {\n\t$0\n}"),
            ("try", "try {\n\t${1}\n} catch {\n\t${0:throw}\n}"),
        ],
    ),
    (
        &["Shell (Bash)"],
        &[
            ("fn", "${1:name}() {\n\t$0\n}"),
            ("for", "for ${1:item} in ${2:list}; do\n\t$0\ndone"),
            ("if", "if [ ${1:condition} ]; then\n\t$0\nfi"),
        ],
    ),
    (
        &["HTML", "Vue Component", "Svelte"],
        &[
            ("a", "<a href=\"${1:#}\">${2:text}</a>$0"),
            ("img", "<img src=\"${1:image.png}\" alt=\"${2}\">$0"),
            ("div", "<div class=\"${1:name}\">\n\t$0\n</div>"),
            ("ul", "<ul>\n\t<li>${1:item}</li>$0\n</ul>"),
        ],
    ),
    (
        &["HTML"],
        &[(
            "html5",
            "<!DOCTYPE html>\n<html lang=\"${1:en}\">\n<head>\n\t<meta charset=\"utf-8\">\n\t<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\t<title>${2:Title}</title>\n</head>\n<body>\n\t$0\n</body>\n</html>",
        )],
    ),
    (
        &["CSS", "SCSS", "Less"],
        &[
            (
                "flex",
                "display: flex;\nalign-items: ${1:center};\njustify-content: ${2:center};$0",
            ),
            ("media", "@media (max-width: ${1:768px}) {\n\t$0\n}"),
        ],
    ),
    (
        &["Markdown"],
        &[
            ("link", "[${1:text}](${2:address})$0"),
            ("code", "```${1:text}\n$0\n```"),
            (
                "table",
                "| ${1:Name} | ${2:Value} |\n|---|---|\n| ${3} | ${4} |$0",
            ),
        ],
    ),
];
