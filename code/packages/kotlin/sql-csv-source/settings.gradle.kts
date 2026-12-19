rootProject.name = "sql-csv-source"

includeBuild("../csv-parser")
includeBuild("../sql-execution-engine")
includeBuild("../test-bootstrap") { name = "test-bootstrap-kt" }
