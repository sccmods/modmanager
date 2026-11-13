// Headless: print disassembly. Args: <outFile> <hexStart> <hexEnd> [...pairs]
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import java.io.*;
public class Disasm extends GhidraScript {
    @Override public void run() throws Exception {
        String[] a = getScriptArgs();
        PrintWriter out = new PrintWriter(new FileWriter(a[0], true));
        AddressSpace sp = currentProgram.getAddressFactory().getDefaultAddressSpace();
        for (int i = 1; i + 1 < a.length; i += 2) {
            Address s = sp.getAddress(Long.parseLong(a[i], 16)), e = sp.getAddress(Long.parseLong(a[i + 1], 16));
            out.println("==== " + a[i] + "-" + a[i + 1]);
            InstructionIterator it = currentProgram.getListing().getInstructions(new AddressSet(s, e), true);
            while (it.hasNext()) { Instruction ins = it.next(); out.println(ins.getAddress() + "  " + ins); }
        }
        out.close();
    }
}
