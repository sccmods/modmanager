// Headless helper: decompile functions at the given addresses (creating them if needed).
// Args: <outFile> <hexAddr>...   An address prefixed with '+' is also followed into its direct callees once.
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.app.cmd.disassemble.DisassembleCommand;
import ghidra.app.cmd.function.CreateFunctionCmd;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.*;
import java.io.*;
import java.util.*;

public class Decomp extends GhidraScript {
    Function ensure(Address a) {
        Function f = getFunctionAt(a);
        if (f != null) return f;
        f = getFunctionContaining(a);
        if (f != null) return f;
        if (getInstructionAt(a) == null) {
            new DisassembleCommand(a, null, true).applyTo(currentProgram, monitor);
        }
        CreateFunctionCmd c = new CreateFunctionCmd(a);
        c.applyTo(currentProgram, monitor);
        return getFunctionAt(a);
    }

    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        PrintWriter out = new PrintWriter(new FileWriter(args[0], true));
        DecompInterface di = new DecompInterface();
        DecompileOptions opt = new DecompileOptions();
        di.setOptions(opt);
        di.openProgram(currentProgram);
        AddressFactory af = currentProgram.getAddressFactory();
        LinkedHashSet<Address> todo = new LinkedHashSet<>();
        Set<Address> follow = new HashSet<>();
        for (int i = 1; i < args.length; i++) {
            String s = args[i];
            boolean fol = s.startsWith("+");
            if (fol) s = s.substring(1);
            Address a = af.getDefaultAddressSpace().getAddress(Long.parseLong(s, 16));
            todo.add(a);
            if (fol) follow.add(a);
        }
        // Make sure callees exist as functions so calls decompile with sane signatures.
        List<Address> order = new ArrayList<>(todo);
        for (Address a : order) {
            Function f = ensure(a);
            if (f == null) continue;
            if (f.getName().startsWith("FUN_")) f.setName("f_" + a.toString().replaceFirst("^0+", ""), SourceType.USER_DEFINED);
            for (Instruction ins : currentProgram.getListing().getInstructions(f.getBody(), true)) {
                if (!ins.getFlowType().isCall()) continue;
                for (Address t : ins.getFlows()) {
                    Function g = ensure(t);
                    if (follow.contains(a) && g != null && !todo.contains(t)) todo.add(t);
                }
            }
        }
        for (Address a : todo) {
            Function f = ensure(a);
            if (f == null) { out.println("// no function at " + a); continue; }
            DecompileResults r = di.decompileFunction(f, 60, monitor);
            out.println("// ======== " + a + " " + f.getName());
            if (r != null && r.decompileCompleted()) out.println(r.getDecompiledFunction().getC());
            else out.println("// decompile failed: " + (r == null ? "null" : r.getErrorMessage()));
        }
        out.close();
        di.dispose();
    }
}
