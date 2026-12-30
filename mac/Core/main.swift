// The core's binary is two things: the core process, started through Launch Services, and with --mcp the stdio tool an
// AI agent starts from a terminal (MCPTool.swift), which takes no lock and opens nothing of the core's.
import Foundation

if CommandLine.arguments.contains("--mcp") { MCPTool.run() }
CoreApp.main()
