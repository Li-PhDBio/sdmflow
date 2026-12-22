import java.util.HashMap;
import java.util.Map;
import java.util.prefs.AbstractPreferences;
import java.util.prefs.Preferences;
import java.util.prefs.PreferencesFactory;

public final class LocalPreferences implements PreferencesFactory {
    private final Node system = new Node(null, "");
    private final Node user = new Node(null, "");
    public Preferences userRoot() { return user; }
    public Preferences systemRoot() { return system; }
    private static final class Node extends AbstractPreferences {
        private final Map<String,String> values = new HashMap<>();
        private final Map<String,Node> children = new HashMap<>();
        Node(Node parent, String name) { super(parent,name); }
        protected void putSpi(String k,String v) { values.put(k,v); }
        protected String getSpi(String k) { return values.get(k); }
        protected void removeSpi(String k) { values.remove(k); }
        protected void removeNodeSpi() {
            values.clear();
            children.clear();
            if (parent()!=null) ((Node)parent()).children.remove(name());
        }
        protected String[] keysSpi() { return values.keySet().toArray(new String[0]); }
        protected String[] childrenNamesSpi() { return children.keySet().toArray(new String[0]); }
        protected AbstractPreferences childSpi(String name) {
            return children.computeIfAbsent(name, n -> new Node(this,n));
        }
        protected void syncSpi() {}
        protected void flushSpi() {}
    }
}
