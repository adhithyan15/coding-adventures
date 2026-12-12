// ===========================================================================
// Standalone TF01 self-corpus CLI runner for fsharp/test-bootstrap (TF01m §8)
// ===========================================================================

module CodingAdventures.TestBootstrap.FSharp.Cli.Program

open System
open System.IO
open System.Text
open CodingAdventures.TestBootstrap.FSharp.Tfv
open CodingAdventures.TestBootstrap.FSharp.L0

[<Literal>]
let private CorpusRelativePath = "code/specs/fixtures/test-bootstrap-v1/cases.tfv"

let private findCorpusPath () : string =
    let starts = [ Directory.GetCurrentDirectory(); AppContext.BaseDirectory ]

    let rec walk (dir: DirectoryInfo) : string option =
        if isNull dir then
            None
        else
            let candidate = Path.Combine(dir.FullName, "code", "specs", "fixtures", "test-bootstrap-v1", "cases.tfv")
            if File.Exists(candidate) then Some candidate else walk dir.Parent

    match starts |> List.tryPick (fun s -> walk (DirectoryInfo s)) with
    | Some path -> path
    | None ->
        raise (FileNotFoundException(sprintf "could not locate %s above working directory or application base" CorpusRelativePath))

[<EntryPoint>]
let main (argv: string[]) : int =
    try
        Console.OutputEncoding <- UTF8Encoding(false)
    with :? IOException ->
        ()

    match RunOptions.tryParseArgs argv with
    | Error _ ->
        L0Runner.runMain (Suite()) argv
    | Ok _ ->
        try
            let corpusPath = findCorpusPath ()
            let text = File.ReadAllText(corpusPath, UTF8Encoding(false, true))
            try
                let suite = SelfCorpus.buildSuiteFromText text
                L0Runner.runMain suite argv
            with :? InvalidTfvException as ex ->
                Console.Error.Write(sprintf "test-bootstrap: %s failed to parse: %s\n" CorpusRelativePath ex.Message)
                1
        with ex ->
            Console.Error.Write(sprintf "test-bootstrap: %s\n" ex.Message)
            1
